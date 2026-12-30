use pdf_core::{
    layout::TextLayout,
    table::{
        models::{CellPadding, TableCellLayout, TableElement, TableLayoutResult},
        table_layout::TableLayoutEngine,
        table_row::TableRow,
    },
    template::models::FormatterContext,
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::{json, Value};

const PAGE: f32 = 600.0;

fn build(extra: Value, width: f32, header: &str) -> (TableLayoutResult, Vec<Vec<f32>>) {
    let mut pdf = PdfDocument::new("padding test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let mut table = json!({
        "x":0, "y":0, "width":width, "height":48, "fieldName":"items", "style":{"fontSize":10},
        "columns":[{"id":"a", "header":header, "fieldName":"a", "width":width,
            "headerStyle":{"fontWeight":"bold", "textAlign":"center"}, "bodyStyle":{}}]
    });
    for (key, value) in extra.as_object().unwrap() {
        table[key] = value.clone();
    }
    let table: TableElement = serde_json::from_value(table).unwrap();
    let ctx = FormatterContext::default();
    let layout = TableLayoutEngine::build(&fonts, PAGE, &table, &json!({"items":[{"a":"Chữ"}]}), ctx.clone());
    // Bề rộng thật khi vẽ chữ đậm.
    let drawn = |cell: &TableCellLayout| {
        TableRow::measure_cell(&fonts, PAGE, cell, &ctx)
            .lines
            .iter()
            .map(|l| l.runs.iter().map(|r| TextLayout::measure_string(&fonts, &r.text, 10.0, true, false)).sum())
            .collect()
    };
    let lines = layout.headers.iter().flat_map(|r| &r.cells).map(drawn).collect();
    (layout, lines)
}

#[test]
fn old_templates_keep_their_layout() {
    let (t, _) = build(json!({}), 200.0, "A");
    assert_eq!(t.headers[0].cells[0].pad, CellPadding::HEADER);
    assert_eq!(t.rows[0].cells[0].pad, CellPadding::ROW);
    assert!((t.headers[0].height - 24.0).abs() < 0.01);
    // 10 * 1.5 + 3 + 3
    assert!((t.rows[0].height - 21.0).abs() < 0.01);
}

#[test]
fn bold_header_stays_inside_its_padding() {
    for width in (30..160).step_by(9) {
        let width = width as f32;
        for left in [2.0, 8.0] {
            let (_, cells) = build(json!({"headerPadding":{"left":left}}), width, "Thành tiền thanh toán MWMWMW");
            let room = width - left - 2.0;
            assert!(cells[0].iter().all(|w| *w <= room + 0.01), "{width} {left}: {:?}", cells[0]);
        }
    }
}

#[test]
fn spaces_at_line_breaks_are_dropped() {
    let mut pdf = PdfDocument::new("padding test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let (t, _) = build(json!({}), 45.0, "Số thứ tự");
    let lines = TableRow::measure_cell(&fonts, PAGE, &t.headers[0].cells[0], &FormatterContext::default()).lines;
    assert!(lines.len() > 1);
    for line in &lines {
        let text: String = line.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(text, text.trim());
    }
}

#[test]
fn vertical_padding_grows_header_and_rows() {
    let (t, _) = build(json!({"headerPadding":{"top":10, "bottom":6}, "rowPadding":{"top":5, "bottom":4}}), 200.0, "A");
    // 18 + 16
    assert!((t.headers[0].height - 34.0).abs() < 0.01);
    assert!((t.rows[0].height - 27.0).abs() < 0.01);
    assert!((t.rows[0].y - 34.0).abs() < 0.01);
}

#[test]
fn invalid_sides_fall_back_to_default() {
    let (t, _) = build(json!({"rowPadding":{"left":-3, "right":null, "top":0}}), 200.0, "A");
    assert_eq!(t.rows[0].cells[0].pad, CellPadding { top: 0.0, ..CellPadding::ROW });
}
