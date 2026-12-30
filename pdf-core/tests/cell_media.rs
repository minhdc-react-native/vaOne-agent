use pdf_core::{
    models::PdfTemplate,
    renderer::render_bytes,
    table::{models::{TableElement, TableRowLayout}, table_layout::TableLayoutEngine, table_row::TableRow},
    template::models::FormatterContext,
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::{json, Value};

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn table(media: Value) -> Value {
    json!({"type":"table","x":40,"y":60,"width":300,"height":48,"fieldName":"ds","style":{"borderWidth":1,"borderColor":"#000000"},
        "columns":[{"id":"a","header":"Mã","fieldName":"ma","width":200,"bodyStyle":{},"media":media},{"id":"b","header":"Tên","fieldName":"ten","width":100,"bodyStyle":{}}]})
}

fn rows(media: Value, data: Value, split: Option<f32>) -> Vec<TableRowLayout> {
    let mut pdf = PdfDocument::new("media");
    let fonts = load_fonts(&mut pdf).unwrap();
    let table: TableElement = serde_json::from_value(table(media)).unwrap();
    let ctx = FormatterContext::default();
    let rows = TableLayoutEngine::build(&fonts, 1123.0, &table, &data, ctx.clone()).rows;
    match split {
        Some(max) => TableRow::split_tall_rows(&fonts, 1123.0, rows, max, &ctx),
        None => rows,
    }
}

#[test]
fn row_grows_to_the_media_height() {
    let out = rows(json!({"kind":"qr","height":60,"width":60}), json!({"ds":[{"ma":"A1","ten":"x"},{"ma":null,"ten":"x"}]}), None);
    assert_eq!(out[0].height, 66.0);
    assert!((out[1].height - 22.5).abs() < 0.01, "ô trống không giữ chỗ: {}", out[1].height);
}

#[test]
fn split_row_prints_media_once() {
    let out = rows(json!({"kind":"qr","height":60}), json!({"ds":[{"ma":"A1","ten":"dòng ".repeat(400)}]}), Some(300.0));
    assert!(out.len() > 1);
    assert_eq!(out[0].cells[0].content, "A1");
    assert!(out[1..].iter().all(|r| r.cells[0].content.is_empty()));
    // Ảnh cao hơn trang vẫn được giữ lại một phần, không mất dòng.
    assert_eq!(rows(json!({"kind":"qr","height":400}), json!({"ds":[{"ma":"A1","ten":""}]}), Some(300.0)).len(), 1);
}

#[test]
fn every_kind_is_drawn() {
    let size = |media: Value, value: &str| {
        let doc: PdfTemplate = serde_json::from_value(json!({"name":"t","width":794,"height":1123,"elements":[table(media)]})).unwrap();
        render_bytes(vec![doc], vec![json!({"ds":[{"ma":value,"ten":"x"}]})], &mut |_| {}).unwrap().len()
    };
    let blank = size(json!({"kind":"ean13","height":40}), "không hợp lệ");
    for (kind, value) in [("image", PNG), ("qr", "ABC"), ("code128", "ABC-123"), ("ean13", "893850123456")] {
        assert!(size(json!({"kind":kind,"height":40}), value) > blank + 50, "{kind}");
    }
    size(json!({"kind":"image","height":40}), "không phải ảnh");
}
