//! Nhận trực tiếp từ hệ thống hóa đơn điện tử M-Invoice của cửa hàng
//! (`https://<mst>.minvoice.app/api`), bằng cấu hình khai báo trên web.
//! API chỉ trả hóa đơn do cửa hàng phát hành, tức chỉ có bán ra và bán ra MTT.

use std::collections::HashMap;

use chrono::{DateTime, Days, FixedOffset, NaiveDate};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use url::Url;

use super::upload_format::{is_cash_register, take};
use crate::api::http;

const PAGE_SIZE: usize = 25;

/// Cấu hình hóa đơn điện tử đã khai báo trên web. Không derive Debug để mật khẩu
/// không lọt vào log; chỉ giữ trong bộ nhớ khi đang chạy.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct EInvoiceConfig {
    pub url: String,
    username: String,
    password: String,
    tax_code: String,
    /// Chỉ nhận ký hiệu này; trống là mọi ký hiệu.
    invoice_symbol: String,
}

impl EInvoiceConfig {
    pub fn username(&self) -> &str {
        self.username.trim()
    }

    pub fn validate(&self) -> Result<(), String> {
        let url = Url::parse(self.url.trim()).ok();
        if !url.is_some_and(|u| u.scheme() == "https" && u.has_host()) {
            return Err("Địa chỉ API M-Invoice phải bắt đầu bằng https://".into());
        }
        if self.username.trim().is_empty() || self.password.is_empty() {
            return Err("Cấu hình M-Invoice thiếu tên đăng nhập hoặc mật khẩu".into());
        }
        Ok(())
    }
}

pub struct Client {
    config: EInvoiceConfig,
    token: String,
}

impl Client {
    pub async fn login(config: EInvoiceConfig, delay: u64) -> Result<Self, String> {
        let mut client = Self { config, token: String::new() };
        client.refresh(delay).await?;
        Ok(client)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.config.url.trim().trim_end_matches('/'))
    }

    async fn refresh(&mut self, delay: u64) -> Result<(), String> {
        let body = json!({ "userName": self.config.username.trim(), "password": self.config.password });
        let res = http::post(&self.url("/Account/Login"), &body, None, Some(delay), None).await?;
        self.token = match text(&res, "token") {
            token if !token.is_empty() => token,
            _ => return Err(message(&res).unwrap_or("M-Invoice không trả về token".into())),
        };
        Ok(())
    }

    /// Trang hóa đơn kèm chi tiết, và tổng số hóa đơn trong khoảng ngày.
    pub async fn page(
        &mut self,
        from_date: &str,
        to_date: &str,
        page: usize,
        delay: u64,
    ) -> Result<(Vec<Value>, usize), String> {
        let start = page * PAGE_SIZE;
        let body = json!({
            "tuNgay": from_date,
            "denNgay": to_date,
            "khieu": self.config.invoice_symbol.trim(),
            "start": start,
            "count": PAGE_SIZE,
            "coChiTiet": true,
        });
        let url = self.url("/InvoiceApi78/GetInvoices");
        let mut res = http::post(&url, &body, None, Some(delay), Some(self.headers())).await;
        if matches!(&res, Err(e) if e.starts_with("HTTP 401")) {
            self.refresh(delay).await?;
            res = http::post(&url, &body, None, Some(delay), Some(self.headers())).await;
        }
        read_page(res?, start)
    }

    pub fn is_last(&self, page: usize, total: usize) -> bool {
        (page + 1) * PAGE_SIZE >= total
    }

    fn headers(&self) -> HashMap<String, String> {
        // M-Invoice dùng "Bear", không phải "Bearer".
        HashMap::from([("Authorization".to_string(), format!("Bear {}", self.token))])
    }

    /// Mã số thuế người bán khi hóa đơn không ghi.
    pub fn tax_code<'a>(&'a self, store_tax_code: &'a str) -> &'a str {
        match self.config.tax_code.trim() {
            "" => store_tax_code,
            tax_code => tax_code,
        }
    }
}

fn read_page(mut res: Value, start: usize) -> Result<(Vec<Value>, usize), String> {
    let total = number(&res["total"]).map(|n| n as usize);
    let items = match take(&mut res, "data") {
        Value::Array(items) => items,
        _ if total == Some(0) => Vec::new(),
        _ => return Err(message(&res).unwrap_or("M-Invoice trả dữ liệu không đúng định dạng".into())),
    };
    let total = total.unwrap_or(start + items.len());
    if items.is_empty() && start < total {
        return Err(format!("M-Invoice không trả hóa đơn từ vị trí {start}/{total}"));
    }
    Ok((items, total))
}

fn message(res: &Value) -> Option<String> {
    ["error", "message", "Message"].iter().map(|key| text(res, key)).find(|m| !m.is_empty())
}

fn text(item: &Value, key: &str) -> String {
    match &item[key] {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Số có thể ở dạng chuỗi.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::String(s) => s.trim().parse().ok(),
        other => other.as_f64(),
    }
}

fn amount(item: &Value, key: &str) -> f64 {
    number(&item[key]).unwrap_or(0.0)
}

/// Bỏ sai số khi cộng số thực.
fn round(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

/// Ngày lập ở dạng cơ quan thuế trả về: 0 giờ Việt Nam, viết theo giờ UTC.
fn tax_date(issued: &str) -> Option<String> {
    let day = match DateTime::parse_from_rfc3339(issued) {
        Ok(time) => time.with_timezone(&FixedOffset::east_opt(7 * 3600)?).date_naive(),
        // Không ghi múi giờ: đã là giờ Việt Nam.
        Err(_) => NaiveDate::parse_from_str(issued.get(..10)?, "%Y-%m-%d").ok()?,
    };
    Some(format!("{}T17:00:00Z", day.checked_sub_days(Days::new(1))?))
}

/// Trạng thái M-Invoice sang trạng thái của cơ quan thuế.
fn tax_status(status: &str) -> u8 {
    match status {
        "0" => 1,
        "1" => 6,
        "2" => 3,
        "3" => 2,
        "5" => 5,
        "6" => 4,
        _ => 7,
    }
}

/// Mã thuế M-Invoice: (nhãn thuế suất, giá trị).
fn tax_rate(code: &Value) -> (String, f64) {
    match number(code) {
        Some(rate) if rate >= 0.0 => (format!("{rate}%"), round(rate / 100.0)),
        Some(rate) if rate == -1.0 => ("KCT".into(), 0.0),
        _ => ("KKKNT".into(), 0.0),
    }
}

pub enum Mapped {
    Invoice(Value),
    /// Bán ra thường khi đang nhận MTT hoặc ngược lại.
    OtherType,
    /// Chưa ký, hoặc không phải hóa đơn theo Nghị định 123.
    Skipped,
    Invalid(String),
}

/// Đưa về dạng API nhập hóa đơn, cùng cách ghép trường như plugin C# trước đây
/// (gửi tới cùng API), thêm `nbmst` và `khmshdon`: thiếu chúng thì máy chủ không
/// nhận ra hóa đơn đã nhận từ cơ quan thuế và lưu thành hai bản.
pub fn map_invoice(item: &Value, invoice_type: u8, seller_tax_code: &str) -> Mapped {
    if text(item, "is_success") != "1" {
        return Mapped::Skipped;
    }
    let full_serial = text(item, "inv_invoiceSeries");
    let mut chars = full_serial.chars();
    let Some(model) = chars.next().and_then(|c| c.to_digit(10)) else { return Mapped::Skipped };
    let serial = chars.as_str();
    if !serial.starts_with(['C', 'K']) {
        return Mapped::Skipped;
    }
    if is_cash_register(serial) != (invoice_type == 4) {
        return Mapped::OtherType;
    }
    let Ok(invoice_number) = text(item, "inv_invoiceNumber").parse::<u64>() else {
        return Mapped::Invalid("Hóa đơn không có số".into());
    };
    let Some(date) = tax_date(&text(item, "inv_invoiceIssuedDate")) else {
        return Mapped::Invalid("Ngày lập không hợp lệ".into());
    };
    let id = text(item, "inv_invoiceAuth_id");
    let lines = match item["details"].as_array() {
        Some(lines) if !lines.is_empty() => lines,
        _ => return Mapped::Invalid("Hóa đơn không có chi tiết hàng hóa".into()),
    };

    // Giữ thứ tự xuất hiện của các mức thuế suất.
    let mut rates: Vec<(String, f64, f64)> = Vec::new();
    let mut goods = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        let (label, rate) = tax_rate(&line["ma_thue"]);
        let (before_tax, tax) = (amount(line, "inv_TotalAmountWithoutVat"), amount(line, "inv_vatAmount"));
        match rates.iter_mut().find(|(l, ..)| *l == label) {
            Some((_, sum, sum_tax)) => {
                *sum += before_tax;
                *sum_tax += tax;
            }
            None => rates.push((label.clone(), before_tax, tax)),
        }
        let after_tax = number(&line["inv_TotalAmount"]).unwrap_or(round(before_tax + tax));
        goods.push(json!({
            "idhdon": id,
            "id": uuid::Uuid::new_v4().to_string(),
            "tchat": number(&line["tchat"]).unwrap_or(1.0) as i64,
            "stt": number(&line["stt_rec0"]).map_or(index as i64 + 1, |n| n as i64),
            "mhhdvu": text(line, "inv_itemCode"),
            "ten": text(line, "inv_itemName"),
            "dvtinh": text(line, "inv_unitCode"),
            "sluong": amount(line, "inv_quantity"),
            "dgia": amount(line, "inv_unitPrice"),
            "tlckhau": amount(line, "inv_discountPercentage"),
            "stckhau": amount(line, "inv_discountAmount"),
            "thtien": before_tax,
            "ltsuat": label,
            "tsuat": rate,
            "ttkhac": [
                { "ttruong": "Tiền thuế", "kdlieu": "numeric", "dlieu": tax.to_string() },
                { "ttruong": "Thành tiền có thuế", "kdlieu": "numeric", "dlieu": after_tax.to_string() },
            ],
        }));
    }
    let rates: Vec<Value> = rates
        .into_iter()
        // Hóa đơn điều chỉnh giảm có tiền âm: chỉ bỏ mức không phát sinh.
        .filter(|(_, sum, tax)| *sum != 0.0 || *tax != 0.0)
        .map(|(label, sum, tax)| {
            json!({ "tsuat": label, "thtien": round(sum), "tthue": round(tax), "gttsuat": null })
        })
        .collect();

    let buyer_name = text(item, "inv_buyerLegalName");
    let buyer_person = match text(item, "inv_buyerDisplayName") {
        name if name.is_empty() => buyer_name.clone(),
        name => name,
    };
    let seller = match text(item, "inv_sellerTaxCode") {
        tax_code if tax_code.is_empty() => seller_tax_code.to_string(),
        tax_code => tax_code,
    };
    let mut invoice: Map<String, Value> = Map::new();
    let mut set = |key: &str, value: Value| {
        invoice.insert(key.into(), value);
    };
    set("id", id.into());
    set("tdlap", date.into());
    set("khmshdon", model.into());
    set("khhdon", serial.into());
    set("mhdon", model.to_string().into());
    set("shdon", invoice_number.into());
    set("dvtte", text(item, "inv_currencyCode").into());
    set("tgia", number(&item["inv_exchangeRate"]).unwrap_or(1.0).into());
    set("nbmst", seller.into());
    set("nbten", text(item, "tencuahang").into());
    set("nbdchi", text(item, "dchicuahang").into());
    set("nmten", buyer_person.into());
    set("nmtnmua", buyer_name.into());
    set("nmmst", text(item, "inv_buyerTaxCode").into());
    set("nmdchi", text(item, "inv_buyerAddressLine").into());
    set("nmdctdtu", text(item, "inv_buyerEmail").into());
    set("nmstkhoan", text(item, "inv_buyerBankAccount").into());
    set("nmtnhang", text(item, "inv_buyerBankName").into());
    set("mkhang", text(item, "ma_dt").into());
    set("tgtttbso", amount(item, "inv_TotalAmount").into());
    set("ttcktmai", amount(item, "inv_discountAmount").into());
    set("tgtthue", amount(item, "inv_vatAmount").into());
    set("tgtcthue", amount(item, "inv_TotalAmountWithoutVat").into());
    set("tthai", tax_status(&text(item, "trang_thai_hd")).into());
    set("MCCQT", text(item, "macqt").into());
    set("hdhhdvu", goods.into());
    set("thttltsuat", rates.into());
    set("invoiceType", invoice_type.into());
    set("CheckType", "MInvoice".into());
    Mapped::Invoice(Value::Object(invoice))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(patch: Value) -> Value {
        let mut item = json!({
            "inv_invoiceAuth_id": "8d5a2c6e-0d0c-4b53-9a51-3f6f3d1b2a10",
            "is_success": 1, "inv_invoiceSeries": "1C26TAA", "inv_invoiceNumber": "00000012",
            "inv_invoiceIssuedDate": "2026-12-20T00:00:00", "trang_thai_hd": 0,
            "inv_buyerLegalName": "Công ty A", "inv_buyerDisplayName": null,
            "inv_TotalAmount": 218.0, "inv_vatAmount": "18", "inv_TotalAmountWithoutVat": 200,
            "details": [
                { "ma_thue": "10", "inv_TotalAmountWithoutVat": 100, "inv_vatAmount": 10, "inv_itemName": "X" },
                { "ma_thue": 8, "inv_TotalAmountWithoutVat": "100", "inv_vatAmount": 8.0 },
                { "ma_thue": "-1", "inv_TotalAmountWithoutVat": 0, "inv_vatAmount": null },
            ],
        });
        item.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        item
    }

    fn invoice(patch: Value, invoice_type: u8) -> Value {
        match map_invoice(&item(patch), invoice_type, "0101234567") {
            Mapped::Invoice(invoice) => invoice,
            _ => panic!("phải là hóa đơn"),
        }
    }

    #[test]
    fn maps_to_import_format() {
        let got = invoice(json!({}), 2);
        for (key, want) in [
            ("tdlap", json!("2026-12-19T17:00:00Z")),
            ("khmshdon", json!(1)),
            ("khhdon", json!("C26TAA")),
            ("shdon", json!(12)),
            ("nbmst", json!("0101234567")),
            ("nmten", json!("Công ty A")),
            ("tgtthue", json!(18.0)),
            ("tthai", json!(1)),
            ("invoiceType", json!(2)),
        ] {
            assert_eq!(got[key], want, "{key}");
        }
        assert_eq!(
            got["thttltsuat"],
            json!([
                { "tsuat": "10%", "thtien": 100.0, "tthue": 10.0, "gttsuat": null },
                { "tsuat": "8%", "thtien": 100.0, "tthue": 8.0, "gttsuat": null },
            ])
        );
        let goods = got["hdhhdvu"].as_array().unwrap();
        assert_eq!((&goods[0]["ltsuat"], &goods[0]["tsuat"], &goods[1]["stt"]), (&json!("10%"), &json!(0.1), &json!(2)));
        assert_eq!(goods[2]["ltsuat"], "KCT");
    }

    #[test]
    fn keeps_negative_adjustments() {
        let details = json!([{ "ma_thue": "10", "inv_TotalAmountWithoutVat": -50, "inv_vatAmount": -5 }]);
        let got = invoice(json!({ "details": details, "trang_thai_hd": "2" }), 2);
        assert_eq!(got["thttltsuat"][0]["thtien"], json!(-50.0));
        assert_eq!(got["tthai"], 3);
    }

    #[test]
    fn filters_by_state_and_type() {
        let map = |patch: Value, kind| map_invoice(&item(patch), kind, "1");
        assert!(matches!(map(json!({ "is_success": "0" }), 2), Mapped::Skipped));
        assert!(matches!(map(json!({ "inv_invoiceSeries": "AA/20E" }), 2), Mapped::Skipped));
        assert!(matches!(map(json!({ "inv_invoiceSeries": null }), 2), Mapped::Skipped));
        assert!(matches!(map(json!({}), 4), Mapped::OtherType));
        assert!(matches!(map(json!({ "inv_invoiceSeries": "1C26MAA" }), 2), Mapped::OtherType));
        assert!(matches!(map(json!({ "inv_invoiceSeries": "1C26MAA" }), 4), Mapped::Invoice(_)));
        assert!(matches!(map(json!({ "details": [] }), 2), Mapped::Invalid(_)));
        assert!(matches!(map(json!({ "inv_invoiceIssuedDate": "20/12/2026" }), 2), Mapped::Invalid(_)));
    }

    #[test]
    fn reads_dates_pages_and_config() {
        // 17 giờ UTC là 0 giờ hôm sau ở Việt Nam.
        assert_eq!(tax_date("2026-12-19T17:00:00Z").unwrap(), "2026-12-19T17:00:00Z");
        assert_eq!(tax_date("2027-01-01").unwrap(), "2026-12-31T17:00:00Z");

        assert_eq!(read_page(json!({ "data": [1, 2], "total": "30" }), 25).unwrap().1, 30);
        assert!(read_page(json!({ "data": null, "total": 0 }), 0).unwrap().0.is_empty());
        assert_eq!(read_page(json!({ "error": "Hết hạn" }), 0).unwrap_err(), "Hết hạn");
        assert!(read_page(json!({ "data": [], "total": 30 }), 25).is_err());

        let config = |url: &str| EInvoiceConfig {
            url: url.into(), username: "u".into(), password: "p".into(), ..Default::default()
        };
        assert!(config("https://1.minvoice.app/api").validate().is_ok());
        assert!(config("http://1.minvoice.app/api").validate().is_err());
        assert!(EInvoiceConfig { password: String::new(), ..config("https://x") }.validate().is_err());
    }
}
