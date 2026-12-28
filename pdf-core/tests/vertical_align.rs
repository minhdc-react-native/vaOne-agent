use pdf_core::{
    layout::TextLayout,
    models::TextElement,
    table::{models::TableElement, table_layout::TableLayoutEngine},
    template::models::FormatterContext,
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::{json, Value};

const PAGE: f32 = 600.0;

/// Khoảng chữ bị đẩy xuống so với căn trên.
fn offset(vertical_align: Value, auto_height: bool) -> f32 {
    let mut pdf = PdfDocument::new("verticalAlign test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let base_y = |align: Value| {
        let item: TextElement = serde_json::from_value(json!({
            "x":10, "y":20, "width":200, "height":60, "content":"Chữ", "autoHeight":auto_height,
            "style":{"fontSize":10, "verticalAlign":align}
        }))
        .unwrap();
        TextLayout::layout(&fonts, PAGE, &item, &json!({}), FormatterContext::default()).base_y
    };
    base_y(json!("top")) - base_y(vertical_align)
}

#[test]
fn text_moves_inside_its_box() {
    // Một dòng cỡ 10 cao 10 * 1.5 + 3 = 18, khung 60 nên còn trống 42.
    assert_eq!(offset(Value::Null, false), 0.0);
    assert!((offset(json!("middle"), false) - 21.0).abs() < 0.01);
    assert!((offset(json!("bottom"), false) - 42.0).abs() < 0.01);
}

#[test]
fn auto_height_text_has_no_free_space() {
    assert_eq!(offset(json!("bottom"), true), 0.0);
}

#[test]
fn table_align_applies_to_body_but_not_to_header() {
    let mut pdf = PdfDocument::new("verticalAlign test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let table: TableElement = serde_json::from_value(json!({
        "x":0, "y":0, "width":200, "height":48, "fieldName":"items",
        "style":{"verticalAlign":"bottom"},
        "columns":[
            {"id":"a", "header":"A", "fieldName":"a", "width":100, "headerStyle":{}, "bodyStyle":{}},
            {"id":"b", "header":"B", "fieldName":"b", "width":100,
             "headerStyle":{"verticalAlign":"top"}, "bodyStyle":{"verticalAlign":"middle"}}
        ]
    }))
    .unwrap();
    let data = json!({"items":[{"a":"1", "b":"2"}]});
    let result =
        TableLayoutEngine::build(&fonts, PAGE, &table, &data, FormatterContext::default());
    let align = |cells: &[pdf_core::table::models::TableCellLayout]| {
        cells
            .iter()
            .map(|c| c.style.vertical_align.clone().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(align(&result.headers[0].cells), ["middle", "top"]);
    assert_eq!(align(&result.rows[0].cells), ["bottom", "middle"]);
}
