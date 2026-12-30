use crate::auth::get_captcha;
use crate::db::invoice_database::{invoice_date_vietnam, invoice_key, InvoiceDatabase};
use crate::error::TaxSyncError;
use crate::global_request_queue::GlobalRequestQueue;
use crate::models::FetchAllProgress;
use crate::worker::vietnam_today;
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{Datelike, Duration, NaiveDate};
use rand::RngExt;
use regex::Regex;
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use std::future::Future;
use std::io::{Cursor, Read};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::time::{sleep, Duration as TokioDuration};
use tokio_util::sync::CancellationToken;
use zip::ZipArchive;

const URL_EXPORT_XML: &str = "https://hoadondientu.gdt.gov.vn/api/query/invoices/export-xml";

const URL_SCO_EXPORT_XML: &str =
    "https://hoadondientu.gdt.gov.vn/api/sco-query/invoices/export-xml";

const URL_DETAIL: &str = "https://hoadondientu.gdt.gov.vn/api/query/invoices/detail";

const URL_SCO_DETAIL: &str = "https://hoadondientu.gdt.gov.vn/api/sco-query/invoices/detail";

const PAGE_SIZE: usize = 50;

/// Trạng thái xử lý (ttxly) bắt buộc khi tra cứu hóa đơn mua vào. Mỗi lần gọi
/// chỉ lọc một trạng thái nên phải gọi lần lượt:
/// 5 - Đã cấp mã hóa đơn.
/// 6 - Cục thuế đã nhận không mã.
/// 8 - Cục thuế đã nhận hóa đơn có mã khởi tạo từ máy tính tiền.
const PURCHASE_STATUSES: [u8; 3] = [5, 6, 8];

/// Các bộ lọc ttxly cần gọi; hóa đơn bán ra (loại 2, 4) không lọc.
fn status_filters(invoice_type: u8) -> Vec<Option<u8>> {
    match invoice_type {
        1 | 3 => PURCHASE_STATUSES.into_iter().map(Some).collect(),
        _ => vec![None],
    }
}

// pub async fn request_delay(delay_ms: u64) {
//     let duration =
//         rand::rng().random_range(delay_ms.saturating_sub(100)..=delay_ms.saturating_add(100));

//     tokio::time::sleep(std::time::Duration::from_millis(duration)).await;
// }

fn status_error(status: StatusCode) -> anyhow::Error {
    if status == StatusCode::UNAUTHORIZED {
        TaxSyncError::TokenRejected("cơ quan thuế".to_string()).into()
    } else {
        anyhow::anyhow!("Tax API returned HTTP {}", status)
    }
}

/// URL lấy chi tiết JSON; hóa đơn máy tính tiền (loại 3, 4) dùng API riêng.
fn detail_url(invoice_type: u8) -> &'static str {
    match invoice_type {
        3 | 4 => URL_SCO_DETAIL,
        _ => URL_DETAIL,
    }
}

/// Cơ quan thuế báo hóa đơn không có hồ sơ gốc, tức là không có XML để tải.
///
/// Nhận biết theo `message` trong JSON trả về, không theo mã HTTP, vì các lỗi
/// tạm thời của máy chủ cũng có thể dùng cùng mã.
fn is_missing_original(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|body| {
        body["message"]
            .as_str()
            .is_some_and(|message| message.to_lowercase().contains("không tồn tại hồ sơ gốc"))
    })
}

/// Đọc XML trong file ZIP cơ quan thuế trả về.
///
/// Trả None chỉ khi ZIP đọc được nhưng không có dữ liệu XML. ZIP hỏng là lỗi,
/// để lượt sau tải lại thay vì lấy chi tiết JSON.
fn xml_from_zip(bytes: Vec<u8>, shdon: i64) -> Result<Option<String>> {
    if bytes.len() < 4 || bytes[0..2] != [0x50, 0x4B] {
        return Err(
            TaxSyncError::Api(format!("Response không phải ZIP hợp lệ, shdon={shdon}")).into(),
        );
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|err| TaxSyncError::Api(format!("Không đọc được ZIP, shdon={shdon}: {err}")))?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|err| {
            TaxSyncError::Api(format!(
                "Không đọc được file trong ZIP, shdon={shdon}: {err}"
            ))
        })?;

        if !file.name().to_ascii_lowercase().ends_with(".xml") {
            continue;
        }

        let mut content = String::new();
        file.read_to_string(&mut content).map_err(|err| {
            TaxSyncError::Api(format!("Không đọc được XML, shdon={shdon}: {err}"))
        })?;
        if !content.trim().is_empty() {
            return Ok(Some(content));
        }
    }

    Ok(None)
}

pub struct TaxClient {
    http: Client,
    tax_code: String,
    request_id: String,
    request_queue: Arc<GlobalRequestQueue>,
    cancel: CancellationToken,
}

impl TaxClient {
    pub fn new(
        tax_code: String,
        request_queue: Arc<GlobalRequestQueue>,
        cancel: CancellationToken,
    ) -> Result<Self> {
        let http = Client::builder()
            .cookie_store(true)
            .timeout(TokioDuration::from_secs(60))
            .build()?;
        let request_id = uuid::Uuid::new_v4().to_string();
        Ok(Self {
            http,
            tax_code,
            request_id,
            request_queue,
            cancel,
        })
    }

    fn invoice_url(invoice_type: u8, status: Option<u8>, from: &str, to: &str) -> Result<String> {
        let search = format!("tdlap=ge={}T00:00:00;tdlap=le={}T23:59:59", from, to);

        let base = match invoice_type {
            1 => "https://hoadondientu.gdt.gov.vn/api/query/invoices/purchase",
            2 => "https://hoadondientu.gdt.gov.vn/api/query/invoices/sold",
            3 => "https://hoadondientu.gdt.gov.vn/api/sco-query/invoices/purchase",
            4 => "https://hoadondientu.gdt.gov.vn/api/sco-query/invoices/sold",
            _ => bail!("Invalid invoice type: {}", invoice_type),
        };

        let search = match status {
            Some(status) => format!("{search};ttxly=={status}"),
            None => search,
        };

        Ok(format!(
            "{}?sort=ntao:desc&size={}&search={}",
            base,
            PAGE_SIZE,
            url::form_urlencoded::byte_serialize(search.as_bytes()).collect::<String>()
        ))
    }

    /// Tải file ZIP chứa XML. Trả None nếu cơ quan thuế báo hóa đơn không có
    /// hồ sơ gốc; mọi lỗi khác vẫn là lỗi để lượt sau tải lại.
    async fn get_xml_zip(
        &self,
        url: &str,
        query: &[(&str, String)],
        token: &str,
    ) -> anyhow::Result<Option<Vec<u8>>> {
        let url = url.to_string();
        let query = query.to_vec();
        let token = token.to_string();

        let http = self.http.clone();
        let queue = self.request_queue.clone();
        let queue_for_429 = queue.clone();
        let tax_code = self.tax_code.clone();
        queue
            .execute(&tax_code.clone(), &self.cancel, || async move {
                let response = http
                    .get(&url)
                    .header("request-id", uuid::Uuid::new_v4().to_string())
                    .query(&query)
                    .bearer_auth(&token)
                    .send()
                    .await?;

                let status = response.status();

                queue_for_429
                    .check_rate_limit(&tax_code, status, response.headers())
                    .await?;

                if !status.is_success() {
                    let missing = status != StatusCode::UNAUTHORIZED
                        && response
                            .bytes()
                            .await
                            .is_ok_and(|body| is_missing_original(&body));
                    if !missing {
                        return Err(status_error(status));
                    }
                    queue_for_429.reset_blocks(&tax_code);
                    return Ok(None);
                }
                queue_for_429.reset_blocks(&tax_code);

                let bytes = response.bytes().await?.to_vec();
                Ok((!is_missing_original(&bytes)).then_some(bytes))
            })
            .await
    }

    async fn get_json(
        &self,
        url: &str,
        token: &str,
        headers: Option<&[(&str, &str)]>,
    ) -> anyhow::Result<Value> {
        let url = url.to_string();
        let token = token.to_string();
        let headers = headers.map(|h| h.to_vec());

        let http = self.http.clone();
        let queue = self.request_queue.clone();
        let queue_for_429 = queue.clone();
        let tax_code = self.tax_code.clone();

        queue
            .execute(&tax_code.clone(), &self.cancel, || async move {
                let mut request = http
                    .get(&url)
                    .header("request-id", uuid::Uuid::new_v4().to_string())
                    .bearer_auth(&token);

                if let Some(headers) = headers {
                    for (name, value) in headers {
                        request = request.header(name, value);
                    }
                }

                let response = request.send().await?;
                let status = response.status();

                queue_for_429
                    .check_rate_limit(&tax_code, status, response.headers())
                    .await?;

                if !status.is_success() {
                    return Err(status_error(status));
                }
                queue_for_429.reset_blocks(&tax_code);

                response
                    .json::<Value>()
                    .await
                    .context("Invalid tax API JSON response")
            })
            .await
    }

    pub async fn fetch_all<F, Fut, P>(
        &self,
        tax_code: &str,
        invoice_type: u8,
        from_date: &str,
        to_date: &str,
        token: &str,
        invoice_db: &InvoiceDatabase,
        solve_captcha: F,
        mut on_progress: P,
    ) -> Result<Vec<Value>>
    where
        F: Fn(&str) -> Fut,
        Fut: Future<Output = Result<String>>,
        P: FnMut(FetchAllProgress),
    {
        let mut result = Vec::new();

        let mut current = NaiveDate::parse_from_str(from_date, "%Y-%m-%d")?;
        let end = NaiveDate::parse_from_str(to_date, "%Y-%m-%d")?;

        if current > end {
            return Err(
                TaxSyncError::InvalidDateRange("from_date must be <= to_date".to_string()).into(),
            );
        }

        // Tính tổng số tháng cần đồng bộ.
        let mut total_months = 0;
        let mut temp_date = current;

        while temp_date <= end {
            total_months += 1;

            temp_date = if temp_date.month() == 12 {
                NaiveDate::from_ymd_opt(temp_date.year() + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(temp_date.year(), temp_date.month() + 1, 1).unwrap()
            };
        }

        let mut completed_months = 0;

        while current <= end {
            if self.cancel.is_cancelled() {
                return Err(TaxSyncError::Api("Sync cancelled".to_string()).into());
            }

            let first_next_month = if current.month() == 12 {
                NaiveDate::from_ymd_opt(current.year() + 1, 1, 1).unwrap()
            } else {
                NaiveDate::from_ymd_opt(current.year(), current.month() + 1, 1).unwrap()
            };

            let month_end = (first_next_month - Duration::days(1)).min(end);

            let from = current.format("%d/%m/%Y").to_string();
            let to = month_end.format("%d/%m/%Y").to_string();

            let mut page = 0;

            // Thông báo bắt đầu tải tháng.
            on_progress(FetchAllProgress {
                completed_months,
                total_months,
                total_invoices: result.len(),
                current_from: from.clone(),
                current_to: to.clone(),
                page,
            });

            for status in status_filters(invoice_type) {
                let base_url = Self::invoice_url(invoice_type, status, &from, &to)?;
                let mut state: Option<String> = None;

                loop {
                    if self.cancel.is_cancelled() {
                        return Err(TaxSyncError::Api("Sync cancelled".to_string()).into());
                    }

                    page += 1;

                    // Thông báo đang tải trang API.
                    on_progress(FetchAllProgress {
                        completed_months,
                        total_months,
                        total_invoices: result.len(),
                        current_from: from.clone(),
                        current_to: to.clone(),
                        page,
                    });

                    let captcha = if invoice_type == 3 || invoice_type == 4 {
                        let captcha = get_captcha(
                            &self.http,
                            &self.request_queue,
                            &self.tax_code,
                            &self.cancel,
                        )
                        .await?;

                        // Giải captcha bằng hàm do ứng dụng cung cấp.
                        let captcha_value = solve_captcha(&captcha.cvalue).await?;
                        let captcha_value = captcha_value.trim();

                        if captcha_value.is_empty() {
                            return Err(TaxSyncError::Authentication(
                                "Đáp án captcha rỗng".to_string(),
                            )
                            .into());
                        }

                        Some((captcha.ckey, captcha_value.to_string()))
                    } else {
                        None
                    };

                    let captcha_headers: Vec<(&str, &str)> = match captcha.as_ref() {
                        Some((ckey, cvalue)) => {
                            vec![("ckey", ckey.as_str()), ("cvalue", cvalue.as_str())]
                        }
                        None => vec![],
                    };

                    let mut url = url::Url::parse(&base_url)
                        .map_err(|e| TaxSyncError::Authentication(e.to_string()))?;

                    {
                        let mut query = url.query_pairs_mut();

                        if let Some(cursor) = state.as_ref() {
                            query.append_pair("state", cursor);
                        }

                        if let Some((ckey, cvalue)) = captcha.as_ref() {
                            query.append_pair("ckey", ckey);
                            query.append_pair("cvalue", cvalue);
                        }
                    }

                    let request_url = url.to_string();

                    // Gọi API.
                    let response = match self
                        .get_json(&request_url, token, Some(&captcha_headers))
                        .await
                    {
                        Ok(response) => response,

                        Err(err) => {
                            eprintln!("Request URL: {request_url}");
                            eprintln!("Captcha headers: {:?}", captcha_headers);

                            return Err(err);
                        }
                    };

                    if self.cancel.is_cancelled() {
                        return Err(TaxSyncError::Api("Sync cancelled".to_string()).into());
                    }

                    // Nhận dữ liệu hóa đơn của trang hiện tại.
                    if let Some(items) = response["datas"].as_array() {
                        // eprintln!("invoices: {:?}", items);
                        result.extend(items.iter().cloned());
                        let today = vietnam_today().await?;
                        let today_string = today.format("%Y-%m-%d").to_string();

                        if let Some(item) = items.last() {
                            if invoice_date_vietnam(item)? == today_string {
                                let invoice_key = invoice_key(item)?;

                                if invoice_db.invoice_today_exists(
                                    tax_code,
                                    invoice_type,
                                    &invoice_key,
                                )? {
                                    break;
                                }
                            }
                        }
                    }
                    // Cập nhật tiến trình sau mỗi trang.
                    on_progress(FetchAllProgress {
                        completed_months,
                        total_months,
                        total_invoices: result.len(),
                        current_from: from.clone(),
                        current_to: to.clone(),
                        page,
                    });

                    // Kiểm tra cursor phân trang.
                    match response["state"].as_str() {
                        Some(next) if !next.is_empty() => {
                            state = Some(next.to_owned());
                        }
                        _ => break,
                    }
                }
            }

            // Hoàn thành tháng hiện tại.
            completed_months += 1;

            on_progress(FetchAllProgress {
                completed_months,
                total_months,
                total_invoices: result.len(),
                current_from: from.clone(),
                current_to: to.clone(),
                page,
            });

            current = first_next_month;
        }

        if self.cancel.is_cancelled() {
            return Err(TaxSyncError::Api("Sync cancelled".to_string()).into());
        }

        // Sắp xếp hóa đơn theo ngày lập.
        result.sort_by(|a, b| {
            a["tdlap"]
                .as_str()
                .unwrap_or("")
                .cmp(b["tdlap"].as_str().unwrap_or(""))
        });

        Ok(result)
    }

    pub async fn fetch_detail_and_xml(
        &self,
        invoice: &Value,
        token: &str,
    ) -> Result<(Option<Value>, Option<String>)> {
        let xml = self.fetch_xml(invoice, token).await?;

        if xml.is_some() {
            return Ok((None, xml));
        }

        let detail = self.fetch_detail(invoice, token).await?;

        Ok((Some(detail), None))
    }

    async fn fetch_detail(&self, invoice: &Value, token: &str) -> Result<Value> {
        let nbmst: &str = invoice["nbmst"].as_str().context("Missing nbmst")?;

        let khhdon = invoice["khhdon"].as_str().context("Missing khhdon")?;

        let shdon = invoice["shdon"].as_i64().context("Missing shdon")?;

        let khmshdon = invoice["khmshdon"].as_i64().context("Missing khmshdon")?;

        let invoice_type = u8::try_from(
            invoice["invoice_type"]
                .as_u64()
                .context("Missing invoice_type")?,
        )
        .context("invoice_type vượt phạm vi u8")?;

        self.fetch_detail_by_key(nbmst, khhdon, shdon, khmshdon, invoice_type, token)
            .await
    }

    async fn fetch_xml(&self, invoice: &Value, token: &str) -> Result<Option<String>> {
        let nbmst = invoice["nbmst"].as_str().context("Missing nbmst")?;

        let khhdon = invoice["khhdon"].as_str().context("Missing khhdon")?;

        let shdon = invoice["shdon"].as_i64().context("Missing shdon")?;

        let khmshdon = invoice["khmshdon"].as_i64().context("Missing khmshdon")?;

        let invoice_type = u8::try_from(
            invoice["invoice_type"]
                .as_u64()
                .context("Missing invoice_type")?,
        )
        .context("invoice_type vượt phạm vi u8")?;

        self.fetch_xml_by_key(nbmst, khhdon, shdon, khmshdon, invoice_type, token)
            .await
    }

    pub async fn fetch_detail_and_xml_by_key(
        &self,
        nbmst: &str,
        khhdon: &str,
        shdon: i64,
        khmshdon: i64,
        invoice_type: u8,
        token: &str,
    ) -> Result<(Option<Value>, Option<String>)> {
        let xml = self
            .fetch_xml_by_key(nbmst, khhdon, shdon, khmshdon, invoice_type, token)
            .await?;

        if xml.is_some() {
            return Ok((None, xml));
        }

        let detail = self
            .fetch_detail_by_key(nbmst, khhdon, shdon, khmshdon, invoice_type, token)
            .await?;

        Ok((Some(detail), None))
    }

    async fn fetch_detail_by_key(
        &self,
        nbmst: &str,
        khhdon: &str,
        shdon: i64,
        khmshdon: i64,
        invoice_type: u8,
        token: &str,
    ) -> Result<Value> {
        let mut url = reqwest::Url::parse(detail_url(invoice_type))?;

        url.query_pairs_mut()
            .append_pair("nbmst", nbmst)
            .append_pair("khhdon", khhdon)
            .append_pair("shdon", &shdon.to_string())
            .append_pair("khmshdon", &khmshdon.to_string());

        self.get_json(url.as_str(), token, None).await
    }

    pub async fn fetch_xml_by_key(
        &self,
        nbmst: &str,
        khhdon: &str,
        shdon: i64,
        khmshdon: i64,
        invoice_type: u8,
        token: &str,
    ) -> Result<Option<String>> {
        let base_url = match invoice_type {
            1 | 2 => URL_EXPORT_XML,
            3 | 4 => URL_SCO_EXPORT_XML,
            _ => {
                eprintln!("[tax-sync] Loại hóa đơn không hợp lệ: {invoice_type}");
                return Ok(None);
            }
        };

        let result: Result<Option<String>> = async {
            let bytes = self
                .get_xml_zip(
                    base_url,
                    &[
                        ("nbmst", nbmst.to_string()),
                        ("khhdon", khhdon.to_string()),
                        ("shdon", shdon.to_string()),
                        ("khmshdon", khmshdon.to_string()),
                    ],
                    token,
                )
                .await?;

            match bytes {
                Some(bytes) => xml_from_zip(bytes, shdon),
                None => Ok(None),
            }
        }
        .await;

        match &result {
            Ok(Some(_)) => {}
            Ok(None) => {
                eprintln!("[tax-sync] Hóa đơn không có XML, chuyển sang lấy JSON, shdon={shdon}")
            }
            Err(err) => eprintln!("[tax-sync] Lỗi khi lấy XML, shdon={shdon}: {err}"),
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SyncSettings;
    use crate::test_http::serve;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn only_a_readable_zip_without_xml_falls_back_to_json() {
        let xml = |files: &[(&str, &str)]| xml_from_zip(zip_of(files), 1).unwrap();

        assert_eq!(
            xml(&[("invoice.html", "x"), ("invoice.XML", "<x/>")]).as_deref(),
            Some("<x/>")
        );
        // Không có dữ liệu XML: None để lấy chi tiết JSON.
        assert_eq!(xml(&[]), None);
        assert_eq!(xml(&[("invoice.html", "x")]), None);
        assert_eq!(xml(&[("invoice.xml", " \n")]), None);

        // Phản hồi hỏng: báo lỗi để lượt sau tải lại XML.
        let mut cut = zip_of(&[("invoice.xml", "<x/>")]);
        cut.truncate(cut.len() / 2);
        for bytes in [Vec::new(), b"{}".to_vec(), b"<html></html>".to_vec(), cut] {
            assert!(xml_from_zip(bytes, 1).is_err());
        }
    }

    #[test]
    fn purchase_lists_are_fetched_once_per_status() {
        let searches = |invoice_type: u8| -> Vec<String> {
            status_filters(invoice_type)
                .into_iter()
                .map(|status| {
                    let url =
                        TaxClient::invoice_url(invoice_type, status, "01/12/2026", "31/12/2026")
                            .unwrap();
                    let url = url::Url::parse(&url).unwrap();
                    let search = url.query_pairs().find(|(name, _)| name == "search");
                    search.unwrap().1.into_owned()
                })
                .collect()
        };
        let dates = "tdlap=ge=01/12/2026T00:00:00;tdlap=le=31/12/2026T23:59:59";

        for invoice_type in [1, 3] {
            assert_eq!(
                searches(invoice_type),
                [5, 6, 8].map(|status| format!("{dates};ttxly=={status}"))
            );
        }
        for invoice_type in [2, 4] {
            assert_eq!(searches(invoice_type), [dates]);
        }
    }

    #[test]
    fn cash_register_invoices_use_their_own_detail_api() {
        for (invoice_type, sco) in [(1, false), (2, false), (3, true), (4, true)] {
            assert_eq!(detail_url(invoice_type).contains("/sco-query/"), sco);
        }
    }

    fn test_client() -> TaxClient {
        let (_settings, receiver) = tokio::sync::watch::channel(SyncSettings {
            tax_delay_ms: 0,
            ..Default::default()
        });
        TaxClient::new(
            "0101234567".to_string(),
            GlobalRequestQueue::new(receiver),
            CancellationToken::new(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn missing_original_means_no_xml_whatever_the_http_status() {
        const MISSING: &str = r#"{
            "timestamp": "30/12/2026 11:20:32",
            "message": "Không tồn tại hồ sơ gốc của hóa đơn.",
            "details": "",
            "path": "uri=/invoices/export-xml"
        }"#;
        const OTHER: &str = r#"{"message": "Lỗi hệ thống", "path": "uri=/invoices/export-xml"}"#;
        let client = test_client();

        for status in [200, 400, 404, 500] {
            let url = serve(move |_| (status, MISSING));
            let zip = client.get_xml_zip(&url, &[], "t").await.unwrap();
            assert_eq!(zip, None, "HTTP {status}");
        }

        // Lỗi khác, token bị từ chối và 429 vẫn là lỗi để tải lại XML.
        for (status, body) in [(500, OTHER), (404, ""), (401, MISSING), (429, MISSING)] {
            let url = serve(move |_| (status, body));
            assert!(
                client.get_xml_zip(&url, &[], "t").await.is_err(),
                "HTTP {status}"
            );
        }
    }

    #[tokio::test]
    async fn only_http_401_means_the_token_was_rejected() {
        let client = test_client();

        for (status, rejected) in [(401, true), (403, false), (500, false)] {
            let url = serve(move |_| (status, "{}"));
            for error in [
                client.get_json(&url, "t", None).await.unwrap_err(),
                client.get_xml_zip(&url, &[], "t").await.unwrap_err(),
            ] {
                let found = error
                    .downcast_ref::<TaxSyncError>()
                    .is_some_and(TaxSyncError::is_token_rejected);
                assert_eq!(found, rejected, "HTTP {status}: {error}");
            }
        }
    }
}
