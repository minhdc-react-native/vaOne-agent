//! Viền riêng từng cạnh của ô (`style.borders`) cho Bảng và Grid.
//!
//! Hai ô cạnh nhau dùng chung một cạnh nên phải chọn một kiểu nét: ô có khai báo riêng
//! thắng ô không khai báo, có nét thắng không nét, nét dày thắng nét mảnh, sau cùng là ô đứng sau.
//! Bản TypeScript tương ứng: `pdf/edges.ts`, dùng chung `tests/fixtures/edges.cases.json`.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::models::ElementStyle;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BorderSide {
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Borders {
    #[serde(default)]
    pub top: Option<BorderSide>,
    #[serde(default)]
    pub right: Option<BorderSide>,
    #[serde(default)]
    pub bottom: Option<BorderSide>,
    #[serde(default)]
    pub left: Option<BorderSide>,
}

/// Nét đã xác định đủ. `width` bằng 0 là không vẽ.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub style: String,
    pub color: String,
}

/// Một ô, tọa độ tính bằng px * 100.
pub struct EdgeCell<'a> {
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
    pub borders: Option<&'a Borders>,
}

/// Đoạn kẻ: đường ngang thì `at` là Y, đường dọc thì `at` là X.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub vertical: bool,
    pub at: i32,
    pub from: i32,
    pub to: i32,
    pub stroke: Stroke,
}

pub fn units(v: f32) -> i32 {
    (v * 100.0).round() as i32
}

/// Nét chung của bảng, dùng cho cạnh không khai báo riêng.
pub fn base_stroke(style: &ElementStyle) -> Stroke {
    let kind = style.border_style.as_deref().unwrap_or("solid");
    let width = style.border_width.unwrap_or(0.0);
    Stroke {
        width: if kind == "none" { 0.0 } else { width.max(0.0) },
        style: if kind == "none" { "solid" } else { kind }.to_string(),
        color: style.border_color.clone().unwrap_or_else(|| "#000000".to_string()),
    }
}

fn own_stroke(side: &BorderSide, base: &Stroke) -> Stroke {
    let hidden = side.style.as_deref() == Some("none");
    let default = if base.width > 0.0 { base.width } else { 1.0 };
    Stroke {
        width: if hidden { 0.0 } else { side.width.unwrap_or(default).max(0.0) },
        style: side.style.clone().unwrap_or_else(|| base.style.clone()),
        color: side.color.clone().unwrap_or_else(|| base.color.clone()),
    }
}

/// Các ô kề nhau có thể lệch 0,01px do làm tròn: gộp về một vị trí để cùng nằm trên một cạnh.
fn snap(mut values: Vec<i32>) -> HashMap<i32, i32> {
    values.sort_unstable();
    values.dedup();
    let mut last = i32::MIN;
    values
        .into_iter()
        .map(|v| {
            if last == i32::MIN || v - last > 5 {
                last = v;
            }
            (v, last)
        })
        .collect()
}

/// Mọi đoạn kẻ, đã tách ở từng góc ô và chưa ghép. `outer` là viền khung ngoài của cả bảng.
pub fn resolve(cells: &[EdgeCell], base: &Stroke, outer: Option<&Borders>) -> Vec<Segment> {
    let xs = snap(cells.iter().flat_map(|c| [c.x1, c.x2]).collect());
    let ys = snap(cells.iter().flat_map(|c| [c.y1, c.y2]).collect());
    let stops = |m: &HashMap<i32, i32>| {
        let mut v: Vec<i32> = m.values().copied().collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let (cols, rows) = (stops(&xs), stops(&ys));
    let (Some(&left), Some(&right), Some(&top), Some(&bottom)) = (cols.first(), cols.last(), rows.first(), rows.last()) else {
        return Vec::new();
    };

    // (dọc?, vị trí, từ) -> (đến, nét, có khai báo riêng)
    let mut edges = BTreeMap::<(bool, i32, i32), (i32, Stroke, bool)>::new();
    let mut put = |vertical: bool, at: i32, from: i32, to: i32, side: Option<&BorderSide>| {
        let edge = match (vertical, at) {
            (false, y) if y == top => outer.and_then(|o| o.top.as_ref()),
            (false, y) if y == bottom => outer.and_then(|o| o.bottom.as_ref()),
            (true, x) if x == left => outer.and_then(|o| o.left.as_ref()),
            (true, x) if x == right => outer.and_then(|o| o.right.as_ref()),
            _ => None,
        };
        let own = side.is_some();
        let stroke = side.or(edge).map_or_else(|| base.clone(), |s| own_stroke(s, base));
        let stops = if vertical { &rows } else { &cols };
        let start = stops.partition_point(|v| *v < from);
        for pair in stops[start..].windows(2).take_while(|p| p[1] <= to) {
            let key = (vertical, at, pair[0]);
            let wins = match edges.get(&key) {
                None => true,
                Some((_, old, old_own)) if *old_own == own => stroke.width >= old.width,
                Some((_, _, old_own)) => !old_own,
            };
            if wins {
                edges.insert(key, (pair[1], stroke.clone(), own));
            }
        }
    };
    for c in cells {
        let (x1, x2, y1, y2) = (xs[&c.x1], xs[&c.x2], ys[&c.y1], ys[&c.y2]);
        let side = |f: fn(&Borders) -> Option<&BorderSide>| c.borders.and_then(f);
        put(false, y1, x1, x2, side(|b| b.top.as_ref()));
        put(false, y2, x1, x2, side(|b| b.bottom.as_ref()));
        put(true, x1, y1, y2, side(|b| b.left.as_ref()));
        put(true, x2, y1, y2, side(|b| b.right.as_ref()));
    }
    edges
        .into_iter()
        .map(|((vertical, at, from), (to, stroke, _))| Segment { vertical, at, from, to, stroke })
        .collect()
}

/// Ghép các đoạn liền nhau cùng nét, bỏ đoạn không vẽ, rồi kéo dài nét liền để góc khung không bị hở. Nét dày vẽ sau cùng.
pub fn join(segments: Vec<Segment>) -> Vec<Segment> {
    let mut out = Vec::<Segment>::new();
    // Ở mỗi góc: nét dày nhất và số đoạn cùng hướng chạm vào góc đó.
    let mut nodes = HashMap::<(bool, i32, i32), (i32, usize)>::new();
    for s in segments.into_iter().filter(|s| s.stroke.width > 0.0) {
        for end in [s.from, s.to] {
            let (x, y) = if s.vertical { (s.at, end) } else { (end, s.at) };
            let half = nodes.entry((s.vertical, x, y)).or_default();
            half.0 = half.0.max(units(s.stroke.width) / 2);
            half.1 += 1;
        }
        match out.last_mut() {
            Some(l) if l.vertical == s.vertical && l.at == s.at && l.to == s.from && l.stroke == s.stroke => l.to = s.to,
            _ => out.push(s),
        }
    }
    for s in out.iter_mut().filter(|s| s.stroke.style == "solid") {
        let reach = |end: i32| {
            let (x, y) = if s.vertical { (s.at, end) } else { (end, s.at) };
            // Nét vuông góc chạy xuyên qua thì đã che kín, chỉ góc thật sự mới cần kéo dài.
            nodes.get(&(!s.vertical, x, y)).filter(|n| n.1 == 1).map_or(0, |n| n.0)
        };
        let (from, to) = (s.from - reach(s.from), s.to + reach(s.to));
        s.from = from;
        s.to = to;
    }
    out.sort_by(|a, b| a.stroke.width.total_cmp(&b.stroke.width));
    out
}
