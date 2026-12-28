use pdf_core::{
    layout::TextLayout,
    models::{TextElement, TextLayoutResult},
    table::{
        models::{TableElement, TableRowLayout},
        table_layout::TableLayoutEngine,
    },
    template::models::FormatterContext,
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::{json, Value};

const LONG: &str = "Ấm siêu tốc Silver Crest dung tích 1.7 lít công suất 3000W màu xanh";

/// Bảng hai cột cùng nội dung dài, mỗi cột một cấu hình autoHeight.
fn row(first: Value, second: Value) -> TableRowLayout {
    let mut pdf = PdfDocument::new("autoHeight test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let mut table = json!({
        "x":0, "y":0, "width":240, "height":48, "fieldName":"items", "style":{"fontSize":10},
        "columns":[
            {"id":"a", "header":"A", "fieldName":"a", "width":120, "bodyStyle":{}},
            {"id":"b", "header":"B", "fieldName":"b", "width":120, "bodyStyle":{}}
        ]
    });
    for (index, value) in [first, second].into_iter().enumerate() {
        if !value.is_null() {
            table["columns"][index]["autoHeight"] = value;
        }
    }
    let table: TableElement = serde_json::from_value(table).unwrap();
    let data = json!({"items":[{"a":LONG, "b":LONG}]});
    TableLayoutEngine::build(&fonts, 600.0, &table, &data, FormatterContext::default())
        .rows
        .remove(0)
}

#[test]
fn missing_auto_height_means_true() {
    let default = row(Value::Null, Value::Null);
    assert!(default.cells.iter().all(|c| c.auto_height));
    assert_eq!(default.height, row(json!(true), json!(true)).height);
    // Nhiều hơn một dòng: 10 * 1.5 + 6 = 21.
    assert!(default.height > 21.0);
}

#[test]
fn disabled_columns_keep_the_row_at_one_line() {
    assert!((row(json!(false), json!(false)).height - 21.0).abs() < 0.01);
}

#[test]
fn row_still_grows_for_the_other_column() {
    assert_eq!(
        row(json!(false), json!(true)).height,
        row(json!(true), json!(true)).height
    );
}

fn clipped(height: f32, content: &str) -> TextLayoutResult {
    let mut pdf = PdfDocument::new("autoHeight test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let item: TextElement = serde_json::from_value(json!({
        "x":0, "y":0, "width":116, "height":height, "content":content, "style":{"fontSize":10}
    }))
    .unwrap();
    let mut layout = TextLayout::layout(
        &fonts,
        600.0,
        &item,
        &json!({}),
        FormatterContext::default(),
    );
    TextLayout::clip_to_height(&fonts, &item, &mut layout);
    layout
}

fn text(layout: &TextLayoutResult) -> String {
    layout
        .lines
        .iter()
        .flat_map(|l| &l.runs)
        .map(|r| r.text.as_str())
        .collect()
}

#[test]
fn clipped_text_ends_with_ellipsis_and_stays_inside() {
    for (height, lines) in [(18.0, 1), (33.0, 2)] {
        let layout = clipped(height, LONG);
        assert_eq!(layout.lines.len(), lines);
        assert!(text(&layout).ends_with('…'));
        assert!(layout.lines.iter().all(|l| l.width <= 112.0));
    }
}

#[test]
fn text_that_fits_is_untouched() {
    assert_eq!(text(&clipped(18.0, "Ngắn")), "Ngắn");
    assert_eq!(text(&clipped(18.0, "")), "");
}
