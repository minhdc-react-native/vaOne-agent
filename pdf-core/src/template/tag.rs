//! Thẻ định dạng chữ trong nội dung Text:
//! - `<b> <i> <u> <s>` và thẻ gộp ghép các chữ đó, ví dụ `<bi>`, `<bus>`.
//! - `<color=#d00000>`, `<size=16>`; đi kèm thẻ khác được: `<b color=#d00000 size=16>`.
//! - `<br>` xuống dòng.

use crate::models::TextStyle;

/// Ký tự đại diện cho `<br>` trong các đoạn chữ.
pub const LINE_BREAK: char = '\u{2028}';

/// Xuống dòng nằm trong giá trị dữ liệu thì in thành dòng mới; ở đầu và cuối giá trị
/// thì bỏ qua để không thừa dòng trống.
pub fn break_lines(value: &str) -> String {
    let core = value.trim();
    if !core.contains(['\r', '\n']) {
        return value.to_string();
    }
    let start = value.len() - value.trim_start().len();
    let lines = core.replace("\r\n", "\u{2028}").replace(['\r', '\n'], "\u{2028}");
    format!("{}{lines}{}", &value[..start], &value[start + core.len()..])
}

const MIN_SIZE: f32 = 4.0;
const MAX_SIZE: f32 = 200.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub name: String,
    pub color: Option<String>,
    pub size: Option<f32>,
}

fn is_letters(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| "bius".contains(c))
        && name
            .char_indices()
            .all(|(i, c)| !name[i + c.len_utf8()..].contains(c))
}

fn is_name(name: &str) -> bool {
    is_letters(name) || name == "color" || name == "size"
}

impl Tag {
    /// `None`: không phải thẻ định dạng hợp lệ nên bỏ qua thẻ, giữ chữ bên trong.
    pub fn parse(raw: &str) -> Option<Self> {
        let mut parts = raw.split_whitespace();
        let first = parts.next()?;
        let name = first.split('=').next().unwrap_or_default();
        if !is_name(name) {
            return None;
        }
        let mut tag = Tag {
            name: name.to_string(),
            color: None,
            size: None,
        };
        let attributes = if is_letters(name) {
            if first != name {
                return None;
            }
            None
        } else {
            Some(first)
        };
        for part in attributes.into_iter().chain(parts) {
            let (key, value) = part.split_once('=')?;
            let value = value.trim_matches(|c| c == '"' || c == '\'');
            match key {
                "color" => {
                    let hex = value.strip_prefix('#').unwrap_or(value);
                    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                        return None;
                    }
                    tag.color = Some(format!("#{hex}"));
                }
                "size" => {
                    let size = value.parse::<f32>().ok()?;
                    if !(MIN_SIZE..=MAX_SIZE).contains(&size) {
                        return None;
                    }
                    tag.size = Some(size);
                }
                _ => return None,
            }
        }
        Some(tag)
    }

    pub fn is_break(raw: &str) -> bool {
        raw.trim_end_matches('/').trim_end() == "br"
    }
}

/// Các thẻ đang mở, thẻ mở sau được ưu tiên màu và cỡ chữ.
#[derive(Default)]
pub struct TagStack(Vec<Tag>);

impl TagStack {
    pub fn open(&mut self, raw: &str) {
        if let Some(tag) = Tag::parse(raw) {
            self.0.push(tag);
        }
    }

    pub fn close(&mut self, name: &str) {
        if let Some(index) = self.0.iter().rposition(|t| t.name == name) {
            self.0.remove(index);
        } else if is_letters(name) {
            // `<bi>…</b>`: chỉ tắt đúng kiểu được đóng.
            for tag in self.0.iter_mut().filter(|t| is_letters(&t.name)) {
                tag.name.retain(|c| !name.contains(c));
            }
        }
    }

    pub fn style(&self) -> TextStyle {
        let has = |c: char| self.0.iter().any(|t| is_letters(&t.name) && t.name.contains(c));
        TextStyle {
            bold: has('b'),
            italic: has('i'),
            underline: has('u'),
            strike: has('s'),
            color: self.0.iter().rev().find_map(|t| t.color.clone()),
            font_size: self.0.iter().rev().find_map(|t| t.size),
        }
    }
}
