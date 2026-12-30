use pdf_core::{models::PdfTemplate, renderer::{render_bytes, render_bytes_with}};
use serde_json::{json, Value};
use std::collections::HashMap;

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn doc(elements: Value) -> PdfTemplate {
    serde_json::from_value(json!({"name":"t","width":794,"height":1123,"elements":elements})).unwrap()
}
fn table() -> Value {
    json!({"type":"table","x":40,"y":200,"width":300,"height":48,"fieldName":"ds","style":{"borderWidth":1,"borderColor":"#000000"},
        "columns":[{"id":"a","header":"Ảnh","fieldName":"anh","width":100,"bodyStyle":{},"media":{"kind":"image","height":40}},
                   {"id":"b","header":"Link","fieldName":"anh","width":200,"bodyStyle":{}}]})
}
fn image() -> Value {
    json!({"type":"image","x":10,"y":10,"width":50,"height":50,"fieldName":"logo","content":"","style":{}})
}
/// Số ảnh nhúng trong file (không tính lớp trong suốt đi kèm).
fn embedded(pdf: &[u8]) -> usize {
    let doc = lopdf::Document::load_mem(pdf).unwrap();
    doc.objects.values().filter(|o| o.as_stream().is_ok_and(|s| {
        s.dict.get(b"Subtype").and_then(|v| v.as_name()).is_ok_and(|n| n == b"Image")
            && s.dict.get(b"ColorSpace").and_then(|v| v.as_name()).is_ok_and(|n| n != b"DeviceGray")
    })).count()
}

#[test]
fn urls_in_data_are_fetched_once_each() {
    let data = json!({"logo":"https://x.vn/logo.png","ds":[{"anh":"https://x.vn/a.png"},{"anh":"https://x.vn/a.png"},{"anh":"https://x.vn/hong.png"},{"anh":""}]});
    let mut asked = Vec::new();
    let pdf = render_bytes_with(vec![doc(json!([image(), table()]))], vec![data], |urls| {
        asked = urls.clone();
        // Ảnh hỏng không có trong kết quả: bản in vẫn ra, chỗ đó để trống.
        urls.into_iter().filter(|u| !u.contains("hong")).map(|u| (u, PNG.to_string())).collect()
    }, &mut |_| {}).unwrap();
    assert_eq!(asked, ["https://x.vn/a.png", "https://x.vn/hong.png", "https://x.vn/logo.png"]);
    assert_eq!(embedded(&pdf), 2);
}

#[test]
fn grid_image_is_fetched_and_broken_file_is_skipped() {
    let mut child = image();
    child["gridPosition"] = json!({"row":0,"col":0});
    let grid = json!({"type":"grid","name":"g","x":10,"y":10,"width":300,"height":80,"style":{},
        "gridConfig":{"columns":[{"width":"1fr"}],"rows":[{"height":"1fr"}]},"childElements":[child]});
    let mut asked = Vec::new();
    let pdf = render_bytes_with(vec![doc(json!([grid]))], vec![json!({"logo":"https://x.vn/g.png"})], |urls| {
        asked = urls.clone();
        urls.into_iter().map(|u| (u, "data:text/html;base64,PGh0bWw+".to_string())).collect()
    }, &mut |_| {}).unwrap();
    assert_eq!(asked, ["https://x.vn/g.png"]);
    assert_eq!(embedded(&pdf), 0);
}

#[test]
fn no_url_means_no_fetch_and_same_base64_is_embedded_once() {
    let rows: Vec<Value> = (0..120).map(|_| json!({"anh": PNG})).collect();
    let pdf = render_bytes_with(vec![doc(json!([table()]))], vec![json!({"ds": rows})], |_| -> HashMap<String, String> { panic!("không có link") }, &mut |_| {}).unwrap();
    assert_eq!(embedded(&pdf), 1);
}

#[test]
fn without_fetch_urls_stay_blank() {
    let pdf = render_bytes(vec![doc(json!([image()]))], vec![json!({"logo":"https://x.vn/logo.png"})], &mut |_| {}).unwrap();
    assert_eq!(embedded(&pdf), 0);
}
