//! Đưa hóa đơn của nhà cung cấp về dạng API nhập hóa đơn, giống luồng cơ quan
//! thuế (`upload_payload`), và kiểm tra các trường máy chủ bắt buộc phải có.
//! Máy chủ lưu cả lô một lần: một hóa đơn thiếu trường làm hỏng cả lô.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};

/// Ký hiệu hóa đơn khởi tạo từ máy tính tiền: C26MYY, có thể kèm số mẫu ở đầu.
pub fn is_cash_register(serial: &str) -> bool {
    serial
        .trim()
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .chars()
        .nth(3)
        == Some('M')
}

/// Lấy hẳn một trường; không có, hoặc không phải object thì là null.
pub fn take(value: &mut Value, key: &str) -> Value {
    value.get_mut(key).map(Value::take).unwrap_or_default()
}

/// SaveInvoice chia hóa đơn làm hai phần: `keys` để định danh và `data`.
pub fn flatten_save_invoice(item: &mut Value) -> Value {
    let mut part = |name: &str| match take(item, name) {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    let mut invoice = part("keys");
    invoice.extend(part("data").into_iter().filter(|(_, value)| !value.is_null()));
    Value::Object(invoice)
}

pub fn serial(invoice: &Value) -> &str {
    invoice["khhdon"].as_str().unwrap_or("")
}

pub fn invoice_number(invoice: &Value) -> String {
    match &invoice["shdon"] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Nội dung file XML hóa đơn; None nếu không phải (vd. trang báo lỗi).
pub fn read_xml(bytes: &[u8]) -> Option<&str> {
    // Máy chủ không đọc được XML có BOM ở đầu.
    let xml = std::str::from_utf8(bytes).ok()?.trim_start_matches(['\u{feff}', '\u{200b}']).trim();
    xml.contains("<HDon").then_some(xml)
}

/// Mã cố định suy từ thông tin định danh, để nhận lại không sinh hóa đơn mới.
fn stable_id(invoice: &Value) -> String {
    let key = format!(
        "{}|{}|{}|{}",
        invoice["nbmst"].as_str().unwrap_or(""),
        invoice["khmshdon"].to_string().trim_matches('"'),
        serial(invoice),
        invoice_number(invoice)
    );
    // FNV-1a 128 bit: kết quả không đổi giữa các phiên bản.
    let hash = key.bytes().fold(0x6c62272e07bb014262b821756295c58d_u128, |hash, byte| {
        (hash ^ u128::from(byte)).wrapping_mul(0x0000000001000000000000000000013b)
    });
    uuid::Uuid::from_u128(hash).to_string()
}

pub fn has_goods(invoice: &Value) -> bool {
    invoice["hdhhdvu"].as_array().is_some_and(|goods| !goods.is_empty())
}

/// Hoàn thiện hóa đơn để gửi. Err: lý do không gửi được.
pub fn finish(mut invoice: Value, invoice_type: u8, source: &str, xml: Option<&str>) -> Result<Value, String> {
    if serial(&invoice).is_empty() || invoice_number(&invoice).is_empty() {
        return Err("Hóa đơn thiếu ký hiệu hoặc số".into());
    }
    if xml.is_none() && !has_goods(&invoice) {
        return Err("Không có XML và chi tiết hàng hóa".into());
    }
    let id = invoice["id"].as_str().and_then(|id| uuid::Uuid::parse_str(id).ok());
    let id = id.map_or_else(|| stable_id(&invoice), |id| id.to_string());
    let Value::Object(map) = &mut invoice else {
        return Err("Dữ liệu hóa đơn không đúng định dạng".into());
    };
    map.insert("id".into(), id.into());
    map.insert("outOrIn".into(), invoice_type.into());
    map.insert("nguonHDon".into(), source.into());
    map.insert("xml".into(), xml.map_or(Value::Null, |xml| STANDARD.encode(xml).into()));
    for key in ["hdhhdvu", "thttltsuat", "cttkhac", "thttlphi"] {
        if !map.get(key).is_some_and(Value::is_array) {
            map.insert(key.into(), json!([]));
        }
    }
    if map.get("tthai").is_none_or(Value::is_null) {
        map.insert("tthai".into(), 1.into());
    }
    Ok(invoice)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finishes_invoice_for_import() {
        let item = json!({ "khhdon": "C26TAA", "shdon": 5, "nbmst": "1", "khmshdon": 1, "tthai": null });
        assert!(finish(item.clone(), 2, "M-SMI", None).is_err(), "không có chi tiết");
        let xml = read_xml("\u{feff}<HDon></HDon>".as_bytes());
        let got = finish(item.clone(), 2, "M-SMI", xml).unwrap();
        assert_eq!(got["xml"], STANDARD.encode("<HDon></HDon>"));
        assert_eq!((&got["outOrIn"], &got["tthai"], &got["cttkhac"]), (&json!(2), &json!(1), &json!([])));
        assert_eq!(got["nguonHDon"], "M-SMI");
        // Không có mã dạng GUID: mã suy ra phải giống nhau giữa các lần nhận.
        let again = finish(item, 2, "M-SMI", xml).unwrap();
        assert_eq!(got["id"], again["id"]);
        assert!(uuid::Uuid::parse_str(got["id"].as_str().unwrap()).is_ok());

        let id = "8d5a2c6e-0d0c-4b53-9a51-3f6f3d1b2a10";
        let item = json!({ "id": id, "khhdon": "C26TAA", "shdon": "5", "hdhhdvu": [{}] });
        let got = finish(item, 1, "M-SMI", None).unwrap();
        assert_eq!((&got["id"], &got["xml"]), (&json!(id), &Value::Null));
        assert!(finish(json!({ "hdhhdvu": [{}] }), 1, "M-SMI", None).is_err());
    }

    #[test]
    fn reads_supplier_formats() {
        let mut item = json!({
            "_id": "x",
            "keys": { "khhdon": "C26MAA", "shdon": 7, "nbmst": "1" },
            "data": { "tdlap": "2026-12-20", "nbmst": null }
        });
        assert_eq!(
            flatten_save_invoice(&mut item),
            json!({ "khhdon": "C26MAA", "shdon": 7, "nbmst": "1", "tdlap": "2026-12-20" })
        );
        assert!(is_cash_register("1C26MYY") && !is_cash_register("1C26TMM"));
        assert!(read_xml(b"<html>login</html>").is_none() && read_xml(&[0xff, 0xfe]).is_none());
    }
}
