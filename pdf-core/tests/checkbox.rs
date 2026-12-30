use pdf_core::{
    checkbox,
    layout::TextLayout,
    models::{ElementStyle, PdfTemplate},
    renderer::render_bytes,
    table::table_row::TableRow,
    template::models::FormatterContext,
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::json;

fn cell(value: &str) -> String {
    TableRow::apply_format(FormatterContext::default(), value.into(), &Some("BOOL".into()))
}

#[test]
fn reads_common_values() {
    for v in ["true", "True", "C", "c", " Có ", "Y", "yes", "1", "1.0"] {
        assert_eq!(cell(v), "☑", "{v}");
    }
    for v in ["", "  ", "false", "K", "Không", "N", "no", "0", "0.00"] {
        assert_eq!(cell(v), "☐", "{v}");
    }
    for v in ["2", "-1", "abc", "."] {
        assert_eq!(cell(v), v);
    }
}

#[test]
fn splits_marks_from_text() {
    assert_eq!(checkbox::split("a☑☐ b"), ["a", "☑", "☐", " b"]);
    assert_eq!(checkbox::split("☑"), ["☑"]);
    assert_eq!(checkbox::split("ab"), ["ab"]);
}

#[test]
fn mark_is_one_em_wide() {
    let mut pdf = PdfDocument::new("checkbox");
    let fonts = load_fonts(&mut pdf).unwrap();
    for bold in [false, true] {
        assert!((TextLayout::measure_string(&fonts, "☑☐", 11.0, bold, false) - 22.0).abs() < 0.01);
    }
}

#[test]
fn renders_table_and_text() {
    let template: PdfTemplate = serde_json::from_value(json!({
        "name": "t", "width": 794, "height": 1123, "elements": [
            {"id":"a","type":"text","x":40,"y":60,"width":300,"height":20,"fieldName":"ok","content":"{checkbox(value)} Đã duyệt","style":{"fontSize":11}},
            {"id":"b","type":"table","x":40,"y":100,"width":300,"height":48,"fieldName":"ds",
             "columns":[{"id":"c","header":"Chọn","fieldName":"v","width":100,"formatString":"BOOL"}],
             "fixRow":{"row":1,"data":[{"columns":[{"id":"c","header":"Chọn","fieldName":"v","width":100,"formatString":"BOOL"}]}]},"style":{"borderWidth":1,"borderColor":"#000000"}}
        ]
    }))
    .unwrap();
    let render = |rows| render_bytes(vec![template.clone()], vec![json!({"ok": true, "ds": rows})], &mut |_| {}).unwrap();
    let bytes = render(json!([{"v": "C"}, {"v": false}, {"v": null}]));
    assert!(bytes.starts_with(b"%PDF"));
}

#[test]
fn switch_style_changes_width_only_when_asked() {
    let mut pdf = PdfDocument::new("switch");
    let fonts = load_fonts(&mut pdf).unwrap();
    for (style, em) in [(None, 1.0), (Some("box"), 1.0), (Some("switch"), 1.66)] {
        let mut text = "☑☐".to_string();
        checkbox::apply_style(&mut text, style);
        assert_eq!(checkbox::split(&text).len(), 2);
        let width = TextLayout::measure_string(&fonts, &text, 10.0, false, false);
        assert!((width - 20.0 * em).abs() < 0.01, "{style:?} {width}");
    }
}

/// Kiểu công tắc phải tới được cả khối chữ lẫn ô bảng.
#[test]
fn switch_style_reaches_text_and_cells() {
    let bytes = |text: serde_json::Value, body: serde_json::Value| {
        let columns = json!([{"id":"c","header":"Chọn","fieldName":"v","width":100,"formatString":"BOOL","bodyStyle":body}]);
        let template: PdfTemplate = serde_json::from_value(json!({
            "name": "t", "width": 794, "height": 1123, "elements": [
                {"id":"a","type":"text","x":40,"y":60,"width":300,"height":20,"content":"☑ ☐","style":text},
                {"id":"b","type":"table","x":40,"y":100,"width":300,"height":48,"fieldName":"ds","columns":columns,
                 "fixRow":{"row":1,"data":[{"columns":columns}]},"style":{}}
            ]
        }))
        .unwrap();
        render_bytes(vec![template], vec![json!({"ds": [{"v": "C"}, {"v": "K"}]})], &mut |_| {}).unwrap().len()
    };
    let switch = json!({"markStyle": "switch"});
    let plain = bytes(json!({}), json!({}));
    assert_ne!(bytes(switch.clone(), json!({})), plain);
    assert_ne!(bytes(json!({}), switch), plain);
}

#[test]
fn each_state_uses_its_own_color() {
    let style: ElementStyle = serde_json::from_value(json!({"activeColor": "#16a34a", "inactiveColor": "#9ca3af"})).unwrap();
    for mark_style in [None, Some("switch")] {
        let mut text = "☑☐".to_string();
        checkbox::apply_style(&mut text, mark_style);
        let colors: Vec<_> = text.chars().map(|c| checkbox::color(c, &style)).collect();
        assert_eq!(colors, [Some("#16a34a"), Some("#9ca3af")]);
    }
    assert_eq!(checkbox::color('☑', &ElementStyle::default()), None);
}
