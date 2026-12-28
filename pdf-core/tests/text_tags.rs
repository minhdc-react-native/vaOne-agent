use pdf_core::{
    layout::TextLayout,
    models::{TextElement, TextLayoutResult, TextRun},
    template::{models::FormatterContext, parser::Parser, tokenizer::Tokenizer},
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde_json::json;

fn runs(content: &str) -> Vec<TextRun> {
    Parser::parse(
        &Tokenizer::tokenize(content),
        &json!({"a":1000}),
        FormatterContext::default(),
    )
}

/// Kiểu của từng đoạn: chữ cái thẻ, màu, cỡ.
fn describe(content: &str) -> Vec<String> {
    runs(content)
        .iter()
        .map(|r| {
            let s = &r.style;
            let flags: String = [(s.bold, 'b'), (s.italic, 'i'), (s.underline, 'u'), (s.strike, 's')]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, c)| *c)
                .collect();
            let color = s.color.clone().unwrap_or_default();
            let size = s.font_size.map(|v| v.to_string()).unwrap_or_default();
            format!("{}|{flags}|{color}|{size}", r.text)
        })
        .collect()
}

fn layout(content: &str) -> TextLayoutResult {
    let mut pdf = PdfDocument::new("tags");
    let fonts = load_fonts(&mut pdf).unwrap();
    let item: TextElement = serde_json::from_value(json!({
        "x":0, "y":0, "width":300, "height":20, "content":content, "autoHeight":true, "style":{"fontSize":10}
    }))
    .unwrap();
    TextLayout::layout(&fonts, 600.0, &item, &json!({}), FormatterContext::default())
}

fn lines(content: &str) -> Vec<String> {
    layout(content)
        .lines
        .iter()
        .map(|l| l.runs.iter().map(|r| r.text.as_str()).collect())
        .collect()
}

#[test]
fn single_and_combined_tags() {
    assert_eq!(describe("<s>x</s>y"), ["x|s||", "y|||"]);
    assert_eq!(describe("<bius>x</bius>y"), ["x|bius||", "y|||"]);
    assert_eq!(describe("<ub>x</ub>"), ["x|bu||"]);
    assert_eq!(describe("<b><i>x</i>y</b>z"), ["x|bi||", "y|b||", "z|||"]);
    // Đóng một phần của thẻ gộp như bản cũ.
    assert_eq!(describe("<bi>x</b>y"), ["x|bi||", "y|i||"]);
}

#[test]
fn color_and_size() {
    assert_eq!(
        describe("<color=#d00000>x<size=16>y</size></color>z"),
        ["x||#d00000|", "y||#d00000|16", "z|||"]
    );
    assert_eq!(
        describe("<b color=\"#d00000\" size=16>{a}</b>z"),
        ["1000|b|#d00000|16", "z|||"]
    );
    assert_eq!(
        describe("<size=9>x<size=20>y</size>z</size>"),
        ["x|||9", "y|||20", "z|||9"]
    );
}

#[test]
fn unknown_or_invalid_tags_keep_their_text() {
    for tag in ["div", "color=red", "size=999", "bb", "b=1", "b width=3", "color"] {
        assert_eq!(describe(&format!("<{tag}>x")), ["x|||"], "{tag}");
    }
}

#[test]
fn br_starts_a_new_line() {
    for br in ["<br>", "<br/>", "<br />"] {
        assert_eq!(lines(&format!("a {br} b")), ["a", "b"]);
    }
    assert_eq!(lines("a<br><br>b"), ["a", "", "b"]);
    assert_eq!(lines("a<br>"), ["a"]);
    // Enter trong nội dung vẫn không xuống dòng như trước.
    assert_eq!(layout("a\nb").lines.len(), 1);
}

#[test]
fn bigger_text_makes_its_line_taller() {
    // 10 * 1.5 + 20 * 1.5 + 3
    assert!((layout("a<br><size=20>b</size> c").height - 48.0).abs() < 0.01);
    assert!((layout("a<br>b").height - 33.0).abs() < 0.01);
}
