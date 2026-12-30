use pdf_core::{
    layout::TextLayout,
    models::PdfTemplate,
    pagination::{layout_builder::LayoutBuilder, paginator::PageItem},
    template::{models::FormatterContext, tag::break_lines},
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::{json, Value};

fn build(elements: Value, data: Value) -> Vec<PageItem> {
    let mut pdf = PdfDocument::new("lines");
    let fonts = load_fonts(&mut pdf).unwrap();
    let doc: PdfTemplate = serde_json::from_value(json!({"name":"t","width":794,"height":1123,"elements":elements})).unwrap();
    LayoutBuilder::build_items(&doc, &fonts, &data, FormatterContext::default()).unwrap()
}

fn lines(name: Option<&str>, content: &str, data: Value) -> Vec<String> {
    let item = json!({"type":"text","name":name,"x":0,"y":0,"width":300,"height":20,"content":content,"fieldName":"dc","autoHeight":true,"style":{"fontSize":10}});
    match &build(json!([item]), data)[0] {
        PageItem::Text { layout, .. } => layout.lines.iter().map(|l| l.runs.iter().map(|r| r.text.as_str()).collect::<String>().trim().to_string()).collect(),
        _ => panic!("không phải chữ"),
    }
}

#[test]
fn newline_in_data_starts_a_new_line() {
    let data = || json!({"dc":"Số 1\r\nPhường 2\n\nHà Nội\n"});
    assert_eq!(lines(Some("text_1"), "ĐC: {dc}", data()), ["ĐC: Số 1", "Phường 2", "", "Hà Nội"]);
    for name in [None, Some("text_1")] {
        assert_eq!(lines(name, "{UPPER(dc)}", json!({"dc":"a\nb"})), ["A", "B"], "{name:?}");
    }
    // Enter trong mẫu vẫn chỉ là khoảng trắng.
    assert_eq!(lines(Some("text_1"), "a\n{dc}", json!({"dc":"b"})).len(), 1);
    for v in ["", "abc", "\n", "abc\r\n", "\n abc"] {
        assert_eq!(break_lines(v), v);
    }
}

#[test]
fn table_row_grows_and_qr_keeps_the_raw_value() {
    let raw = "a\r\nb\r\nc";
    let col = |id: &str, extra: Value| {
        let mut c = json!({"id":id,"header":id,"fieldName":"","width":100,"bodyStyle":{"fontSize":10}});
        c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        c
    };
    let qr = json!({"kind":"qr","height":20});
    let table = json!({"type":"table","x":0,"y":0,"width":400,"height":48,"fieldName":"ds","style":{"fontSize":10},"columns":[
        col("a", json!({"fieldName":"v"})), col("b", json!({"content":"{v}"})),
        col("c", json!({"fieldName":"v","media":qr})), col("d", json!({"content":"{v}","media":qr}))]});
    let items = build(json!([table]), json!({"ds":[{"v":raw},{"v":"a"}]}));
    let PageItem::Table { layout, .. } = &items[0] else { panic!("không phải bảng") };
    let mut pdf = PdfDocument::new("cell");
    let fonts = load_fonts(&mut pdf).unwrap();
    for cell in &layout.rows[0].cells[..2] {
        let text = serde_json::from_value(json!({"x":0,"y":0,"width":96,"height":20,"content":cell.content,"style":{"fontSize":10}})).unwrap();
        assert_eq!(TextLayout::layout(&fonts, 600.0, &text, &json!({}), FormatterContext::default()).lines.len(), 3);
    }
    assert_eq!([&layout.rows[0].cells[2].content, &layout.rows[0].cells[3].content], [raw, raw]);
    assert!(layout.rows[0].height > 40.0, "{}", layout.rows[0].height);
}
