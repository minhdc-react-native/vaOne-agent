//! QR, Code 128 và EAN-13, vẽ bằng hình vector nên nét ở mọi cỡ in.
//! Bản TypeScript tương ứng: `pdf/barcode.ts`, dùng chung `tests/fixtures/barcode.cases.json`.

use printpdf::{LinePoint, Op, PaintMode, Point, Polygon, PolygonRing, WindingOrder};
use qrcodegen::{QrCode, QrCodeEcc, QrSegment};
use serde::Deserialize;

use crate::fonts::PdfFonts;
use crate::layout::TextLayout;
use crate::models::{ElementStyle, LRCElement, TextElement};
use crate::table::rect::Rect;
use crate::template::expr::literal;
use crate::template::models::FormatterContext;
use crate::text::{draw_text, FONT_SIZE, LINE_HEIGHT};
use crate::utils::Unit;

/// Khai báo trong đối tượng ảnh. Bản cũ không biết trường này nên chỉ bỏ trống chỗ đó.
#[derive(Debug, Clone, Deserialize)]
pub struct Barcode {
    pub kind: String,
    /// Nội dung mã, có thể chứa `{trường}` hoặc công thức.
    #[serde(default)]
    pub value: String,
    #[serde(default, rename = "showText")]
    pub show_text: Option<bool>,
}

/// Các ô đen theo từng hàng, đã gồm lề trắng bắt buộc. Mã vạch chỉ có một hàng.
pub type Matrix = Vec<Vec<bool>>;

const CODE128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213", "221312",
    "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132", "221231", "213212",
    "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211", "212123", "212321", "232121",
    "111323", "131123", "131321", "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331",
    "132131", "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131", "311123",
    "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111", "111224", "111422", "121124",
    "121421", "141122", "141221", "112214", "112412", "122114", "122411", "142112", "142211", "241211", "221114",
    "413111", "241112", "134111", "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112",
    "421211", "212141", "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311",
    "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];
const EAN: [&str; 10] = [
    "0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011", "0110111", "0001011",
];
const EAN_PARITY: [&str; 10] = [
    "LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL",
];

fn quiet(left: usize, bars: Vec<bool>, right: usize) -> Matrix {
    vec![[vec![false; left], bars, vec![false; right]].concat()]
}

/// Chữ số đi theo cặp (bộ C) cho ngắn, còn lại dùng bộ B.
fn code128(value: &str) -> Option<Matrix> {
    let b = value.as_bytes();
    if b.is_empty() || !b.iter().all(|c| (32..127).contains(c)) {
        return None;
    }
    let run = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut codes = Vec::<usize>::new();
    let mut pairs = run(0) >= 4 || (run(0) == b.len() && b.len() == 2);
    codes.push(if pairs { 105 } else { 104 });
    let mut i = 0;
    while i < b.len() {
        let digits = run(i);
        if pairs {
            if digits >= 2 {
                codes.push(usize::from(b[i] - 48) * 10 + usize::from(b[i + 1] - 48));
                i += 2;
            } else {
                codes.push(100);
                pairs = false;
            }
        } else if digits >= 4 && digits % 2 == 0 {
            codes.push(99);
            pairs = true;
        } else {
            codes.push(usize::from(b[i] - 32));
            i += 1;
        }
    }
    let sum = codes[0] + codes.iter().enumerate().map(|(i, c)| i * c).sum::<usize>();
    codes.extend([sum % 103, 106]);
    let mut bars = Vec::new();
    for code in codes {
        for (i, w) in CODE128[code].bytes().enumerate() {
            bars.extend(vec![i % 2 == 0; usize::from(w - 48)]);
        }
    }
    Some(quiet(10, bars, 10))
}

/// Nhận 12 số (tự thêm số kiểm tra) hoặc 13 số đúng số kiểm tra.
pub fn ean13_digits(value: &str) -> Option<String> {
    let value = value.trim();
    if !matches!(value.len(), 12 | 13) || !value.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let sum: usize = value.bytes().take(12).enumerate().map(|(i, c)| usize::from(c - 48) * if i % 2 == 0 { 1 } else { 3 }).sum();
    let full = format!("{}{}", &value[..12], (10 - sum % 10) % 10);
    (value.len() == 12 || full == value).then_some(full)
}

fn ean13(value: &str) -> Option<Matrix> {
    let digits: Vec<usize> = ean13_digits(value)?.bytes().map(|c| usize::from(c - 48)).collect();
    let mut bits = String::from("101");
    for (i, side) in EAN_PARITY[digits[0]].chars().enumerate() {
        let left = EAN[digits[i + 1]];
        if side == 'L' {
            bits += left;
        } else {
            // Bộ G là bộ R đọc ngược.
            bits.extend(left.chars().rev().map(|c| if c == '0' { '1' } else { '0' }));
        }
    }
    bits += "01010";
    for d in &digits[7..] {
        bits.extend(EAN[*d].chars().map(|c| if c == '0' { '1' } else { '0' }));
    }
    bits += "101";
    Some(quiet(11, bits.chars().map(|c| c == '1').collect(), 7))
}

fn qr(value: &str) -> Option<Matrix> {
    if value.is_empty() {
        return None;
    }
    let segments = QrSegment::make_segments(value);
    let code = QrCode::encode_segments_advanced(
        &segments,
        QrCodeEcc::Medium,
        qrcodegen::Version::MIN,
        qrcodegen::Version::MAX,
        None,
        false,
    )
    .ok()?;
    const QUIET: i32 = 2;
    let range = -QUIET..code.size() + QUIET;
    Some(range.clone().map(|y| range.clone().map(|x| code.get_module(x, y)).collect()).collect())
}

/// `None` khi nội dung không hợp với loại mã.
pub fn encode(kind: &str, value: &str) -> Option<Matrix> {
    match kind {
        "qr" => qr(value),
        "code128" => code128(value),
        "ean13" => ean13(value),
        _ => None,
    }
}

/// Gộp các ô đen thành ít hình chữ nhật nhất có thể: x, y, rộng, cao theo số ô.
pub fn rects(matrix: &Matrix) -> Vec<(usize, usize, usize, usize)> {
    let mut out: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (y, row) in matrix.iter().enumerate() {
        let mut x = 0;
        while x < row.len() {
            let start = x;
            while x < row.len() && row[x] {
                x += 1;
            }
            if x == start {
                x += 1;
                continue;
            }
            let width = x - start;
            match out.iter_mut().find(|r| r.0 == start && r.2 == width && r.1 + r.3 == y) {
                Some(above) => above.3 += 1,
                None => out.push((start, y, width, 1)),
            }
        }
    }
    out
}

pub fn draw(ops: &mut Vec<Op>, fonts: &PdfFonts, element: &LRCElement, code: &Barcode, page_height: f32) {
    let value = element.content.as_deref().unwrap_or("").trim();
    let Some(matrix) = encode(&code.kind, value) else {
        return;
    };
    let style = element.style.clone().unwrap_or_default();
    let (x, y, w, h) = (element.x, element.y, element.width, element.height);
    if let Some(bg) = style.background_color.as_deref().filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("transparent")) {
        Rect::fill(ops, fonts, x, page_height - y - h, w, h, bg);
    }

    let (columns, lines) = (matrix[0].len() as f32, matrix.len() as f32);
    let square = lines > 1.0;
    let font_size = style.font_size.unwrap_or(FONT_SIZE);
    let label = if square || code.show_text == Some(false) { 0.0 } else { font_size * LINE_HEIGHT };
    let (cell_w, cell_h, left, top) = if square {
        let size = w.min(h) / columns;
        (size, size, x + (w - size * columns) / 2.0, y + (h - size * lines) / 2.0)
    } else {
        (w / columns, (h - label).max(1.0), x, y)
    };

    ops.push(Op::SetFillColor { col: fonts.parse_color(style.color.as_deref().unwrap_or("#000000")) });
    let point = |x: f32, y: f32| LinePoint {
        p: Point::new(Unit::px_to_mm(x), Unit::px_to_mm(page_height - y)),
        bezier: false,
    };
    let rings = rects(&matrix)
        .into_iter()
        .map(|(c, r, cw, ch)| {
            let (x1, y1) = (left + c as f32 * cell_w, top + r as f32 * cell_h);
            let (x2, y2) = (left + (c + cw) as f32 * cell_w, top + (r + ch) as f32 * cell_h);
            PolygonRing { points: vec![point(x1, y1), point(x2, y1), point(x2, y2), point(x1, y2)] }
        })
        .collect();
    ops.push(Op::DrawPolygon {
        polygon: Polygon { rings, mode: PaintMode::Fill, winding_order: WindingOrder::NonZero },
    });

    if label > 0.0 {
        let content = if code.kind == "ean13" { ean13_digits(value).unwrap_or_default() } else { value.to_string() };
        let text = TextElement {
            name: None,
            x,
            y: y + h - label,
            width: w,
            height: label,
            content: literal(&content),
            field_name: None,
            visible_if: None,
            auto_height: Some(true),
            style: Some(ElementStyle {
                text_align: Some("center".into()),
                background_color: None,
                ..style
            }),
        };
        let mut layout = TextLayout::layout(fonts, page_height, &text, &serde_json::json!({}), FormatterContext::default());
        layout.lines.truncate(1);
        draw_text(ops, fonts, &text, &layout, page_height);
    }
}
