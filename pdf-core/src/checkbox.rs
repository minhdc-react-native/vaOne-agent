//! Ô đánh dấu cho giá trị đúng/sai: `{checkbox(truong)}` hoặc cột có định dạng `BOOL`.
//! Trong nội dung chữ nó là ký tự ☑ / ☐ nên xuống dòng, căn lề như chữ; font không có hai ký tự này nên vẽ bằng nét.
//! Style `markStyle: "switch"` đổi ô vuông thành công tắc lúc dàn chữ, nội dung mẫu vẫn là ☑ / ☐.
//! Bản song song của `pdf/checkbox.ts` bên ai-print-template-designer, các tỉ lệ phải giống nhau.
use crate::border::Border;
use crate::fonts::PdfFonts;
use crate::models::ElementStyle;
use crate::utils::Unit;
use printpdf::{LinePoint, Op, PaintMode, Point, Polygon, PolygonRing, WindingOrder};

pub const CHECKED: char = '☑';
pub const UNCHECKED: char = '☐';
/// Ký tự riêng cho công tắc, chỉ có trong lúc dàn và vẽ chữ.
const SWITCH_ON: char = '\u{E001}';
const SWITCH_OFF: char = '\u{E000}';

// Tỉ lệ theo cỡ chữ. Ô vuông rộng đúng 1 lần cỡ chữ.
const LEFT: f32 = 0.08;
const TOP: f32 = 0.74;
const SIDE: f32 = 0.84;
const STROKE: f32 = 0.07;
/// Công tắc: bề ngang rãnh (cao bằng ô vuông), khoảng hở quanh núm, bề ngang ký tự.
const TRACK: f32 = 1.5;
const GAP: f32 = 0.14;
const SWITCH_WIDTH: f32 = 1.66;
/// Dấu tích, tính theo cạnh ô, gốc ở góc trên trái.
const TICK: [(f32, f32); 6] = [(0.154, 0.546), (0.425, 0.816), (0.85, 0.301), (0.75, 0.219), (0.415, 0.624), (0.246, 0.454)];

pub fn is_mark(ch: char) -> bool {
    width(ch).is_some()
}

/// Bề ngang theo cỡ chữ; không phải ô đánh dấu thì `None`.
pub fn width(ch: char) -> Option<f32> {
    match ch {
        CHECKED | UNCHECKED => Some(1.0),
        SWITCH_ON | SWITCH_OFF => Some(SWITCH_WIDTH),
        _ => None,
    }
}

/// Đổi ô vuông thành công tắc nếu style yêu cầu.
pub fn apply_style(text: &mut String, mark_style: Option<&str>) {
    if mark_style == Some("switch") && text.contains([CHECKED, UNCHECKED]) {
        *text = text.replace(CHECKED, "\u{E001}").replace(UNCHECKED, "\u{E000}");
    }
}

/// Đúng/sai của một giá trị dạng chữ; trống là sai, không nhận ra thì `None`.
pub fn read(value: &str) -> Option<bool> {
    let text = value.trim().to_lowercase();
    match text.as_str() {
        "true" | "c" | "có" | "y" | "yes" => return Some(true),
        "" | "false" | "k" | "không" | "n" | "no" => return Some(false),
        _ => {}
    }
    // 1, 1.0, 0, 0.00
    if !text.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    match text.parse::<f64>() {
        Ok(v) if v == 1.0 => Some(true),
        Ok(v) if v == 0.0 => Some(false),
        _ => None,
    }
}

/// Giá trị lạ thì in nguyên chữ để thấy được dữ liệu sai, không coi là "không".
pub fn format(value: &str) -> String {
    match read(value) {
        Some(true) => CHECKED.to_string(),
        Some(false) => UNCHECKED.to_string(),
        None => value.to_string(),
    }
}

/// Màu riêng của trạng thái đang vẽ, nếu có.
pub fn color(mark: char, style: &ElementStyle) -> Option<&str> {
    if mark == CHECKED || mark == SWITCH_ON { &style.active_color } else { &style.inactive_color }.as_deref()
}

/// Tách chữ thành các đoạn, mỗi ký tự ô đánh dấu là một đoạn riêng.
pub fn split(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, ch) in text.char_indices().filter(|(_, c)| is_mark(*c)) {
        if i > start {
            out.push(&text[start..i]);
        }
        start = i + ch.len_utf8();
        out.push(&text[i..start]);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// `x`: mép trái ký tự, `y`: đường chân chữ (tính từ đáy trang), px.
pub fn draw(ops: &mut Vec<Op>, fonts: &PdfFonts, mark: char, x: f32, y: f32, size: f32, color: &str) {
    let (left, top, side, stroke) = (x + LEFT * size, y + TOP * size, SIDE * size, STROKE * size);
    if mark == SWITCH_ON || mark == SWITCH_OFF {
        let on = mark == SWITCH_ON;
        let (track, gap) = (TRACK * size, GAP * size);
        let knob = side - gap * 2.0;
        let knob_left = if on { left + track - gap - knob } else { left + gap };
        let mut pill = |x: f32, y: f32, w: f32, h: f32, fill: Option<&str>, line: Option<&str>| {
            Border::draw_rect(ops, fonts, x, y, w, h, h / 2.0, fill, line, line.map(|_| stroke), Some("solid"));
        };
        if on {
            pill(left, top, track, side, Some(color), None);
        } else {
            pill(left + stroke / 2.0, top - stroke / 2.0, track - stroke, side - stroke, None, Some(color));
        }
        pill(knob_left, top - gap, knob, knob, Some(if on { "#ffffff" } else { color }), None);
        return;
    }
    let inner = side - stroke;
    Border::draw_rect(
        ops, fonts, left + stroke / 2.0, top - stroke / 2.0, inner, inner, 0.0, None, Some(color), Some(stroke), Some("solid"),
    );
    if mark != CHECKED {
        return;
    }
    let points = TICK
        .iter()
        .map(|(px, py)| LinePoint {
            p: Point::new(Unit::px_to_mm(left + px * side), Unit::px_to_mm(top - py * side)),
            bezier: false,
        })
        .collect();
    ops.push(Op::SaveGraphicsState);
    ops.push(Op::SetFillColor { col: fonts.parse_color(color) });
    ops.push(Op::DrawPolygon {
        polygon: Polygon { rings: vec![PolygonRing { points }], mode: PaintMode::Fill, winding_order: WindingOrder::NonZero },
    });
    ops.push(Op::RestoreGraphicsState);
}
