//! Dàn Khối Grid: mỗi ô xếp các đối tượng con từ trên xuống, hàng tự cao thêm
//! theo nội dung. Bản song song: `pdf/grid.ts` trong ai-print-template-designer.
use crate::edges::{self, units as units_of, Borders, EdgeCell};
use crate::fonts::PdfFonts;
use crate::models::{Element, ElementStyle, GridElement, LRCElement};
use crate::pagination::layout_builder::LayoutBuilder;
use crate::pagination::paginator::PageItem;
use crate::template::models::FormatterContext;
use serde_json::Value;

const DEFAULT_CHILD_HEIGHT: f32 = 20.0;

/// Nhóm hàng không được tách khi sang trang (các hàng dính nhau vì có ô gộp dọc).
/// Tọa độ Y của `items` tính từ đỉnh nhóm.
#[derive(Debug, Clone)]
pub struct GridUnit {
    pub height: f32,
    pub items: Vec<PageItem>,
}

#[derive(Debug, Clone)]
pub struct GridLayout {
    pub units: Vec<GridUnit>,
    pub visible: bool,
}

struct Cell {
    row: usize,
    col: usize,
    row_span: usize,
    col_span: usize,
    /// Đối tượng con đang hiện và chiều cao thật của nó.
    children: Vec<(PageItem, f32)>,
    /// Viền riêng của ô, lưu ở đối tượng đầu tiên và vẫn giữ khi đối tượng đó đang ẩn.
    borders: Option<Borders>,
}

/// Số px của một kích thước: 120, "120", "120px", "3cm", "50%". Không phải số thì `None`.
fn to_px(value: Option<&Value>, parent: f32) -> Option<f32> {
    let text = match value? {
        Value::Number(n) => return n.as_f64().map(|n| n as f32),
        Value::String(s) => s.trim().to_lowercase(),
        _ => return None,
    };
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(text.len());
    let number: f32 = text[..split].parse().ok()?;
    Some(match text[split..].trim() {
        "" | "px" => number,
        "%" => parent * number / 100.0,
        "cm" => number * 96.0 / 2.54,
        "mm" => number * 96.0 / 25.4,
        "pt" => number * 96.0 / 72.0,
        "in" => number * 96.0,
        _ => return None,
    })
}

/// Chia `total` cho các cột (hoặc hàng): phần cố định trước, còn lại chia theo fr.
fn tracks(sizes: &[Value], key: &str, total: f32) -> Vec<f32> {
    if sizes.is_empty() {
        return vec![total];
    }
    let fixed: Vec<Option<f32>> = sizes
        .iter()
        .map(|s| to_px(s.get(key), total).map(|v| v.max(0.0)))
        .collect();
    let weights: Vec<f32> = sizes
        .iter()
        .zip(&fixed)
        .map(|(s, f)| match f {
            Some(_) => 0.0,
            None => s
                .get(key)
                .and_then(Value::as_str)
                .and_then(|s| s.trim().strip_suffix("fr"))
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|w| *w > 0.0)
                .unwrap_or(1.0),
        })
        .collect();
    let rest = (total - fixed.iter().flatten().sum::<f32>()).max(0.0);
    let sum: f32 = weights.iter().sum();
    fixed
        .iter()
        .zip(&weights)
        .map(|(f, w)| f.unwrap_or_else(|| rest * w / sum))
        .collect()
}

fn position(child: &Value, key: &str) -> usize {
    child
        .get("gridPosition")
        .and_then(|p| p.get(key))
        .and_then(Value::as_f64)
        .map_or(1, |v| v.max(0.0) as usize)
}

fn is_filled(color: Option<&str>) -> bool {
    color.is_some_and(|c| !c.is_empty() && !c.eq_ignore_ascii_case("transparent"))
}

fn shape(x: f32, y: f32, width: f32, height: f32, color: Option<String>) -> LRCElement {
    LRCElement {
        name: None,
        x,
        y,
        width,
        height,
        field_name: None,
        content: None,
        visible_if: None,
        style: Some(ElementStyle {
            background_color: color,
            ..Default::default()
        }),
        visible: Some(true),
        barcode: None,
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32, color: Option<String>) -> PageItem {
    let element = shape(x, y, width, height, color);
    PageItem::Rect {
        layout: element.clone(),
        element,
    }
}

/// Đường kẻ tâm nằm đúng tại `x`, `y`. draw_line vẽ lệch lên đúng một nét với
/// đường ngang và lệch phải một nét với đường dọc nên phải bù lại.
fn line(x: f32, y: f32, length: f32, vertical: bool, style: &ElementStyle) -> PageItem {
    let w = style.border_width.unwrap_or(0.0);
    let color = style
        .border_color
        .clone()
        .or_else(|| Some("#000000".to_string()));
    let mut element = if vertical {
        shape(x - w, y, w, length, color)
    } else {
        shape(x, y + w, length, w, color)
    };
    if let Some(s) = element.style.as_mut() {
        s.border_style = style.border_style.clone();
    }
    PageItem::Line {
        layout: element.clone(),
        element,
    }
}

pub fn build(
    fonts: &PdfFonts,
    page_height: f32,
    grid: &GridElement,
    data: &Value,
    ctx: &FormatterContext,
) -> GridLayout {
    let style = grid.style.clone().unwrap_or_default();
    let config = |key: &str| -> &[Value] {
        grid.grid_config
            .as_ref()
            .and_then(|c| c.get(key))
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    };
    let widths = tracks(config("columns"), "width", grid.width);
    let mut heights = tracks(config("rows"), "height", grid.height);
    let (cols, rows) = (widths.len(), heights.len());
    let pad = style.padding.unwrap_or(0.0).max(0.0);

    //------------------------------------------------------------------
    // Xếp đối tượng con vào ô. Mẫu cũ có thể đánh số hàng, cột từ 0.
    //------------------------------------------------------------------
    let children = &grid.child_elements;
    let base = children
        .iter()
        .flat_map(|c| [position(c, "row"), position(c, "col")])
        .min()
        .unwrap_or(1)
        .min(1);
    let mut order: Vec<(usize, usize, &Value)> = children
        .iter()
        .map(|c| (position(c, "row") - base, position(c, "col") - base, c))
        .filter(|(r, c, _)| *r < rows && *c < cols)
        .collect();
    order.sort_by_key(|(r, c, _)| (*r, *c));

    let mut cells = Vec::<Cell>::new();
    let mut owner = vec![vec![usize::MAX; cols]; rows];
    for (r, c, child) in order {
        // Ô đã bị ô khác gộp mất thì nội dung dồn vào ô gộp, không để mất.
        if owner[r][c] == usize::MAX {
            let row_span = position(child, "rowSpan").clamp(1, rows - r);
            let col_span = position(child, "colSpan").clamp(1, cols - c);
            for line in owner.iter_mut().skip(r).take(row_span) {
                for slot in line.iter_mut().skip(c).take(col_span) {
                    if *slot == usize::MAX {
                        *slot = cells.len();
                    }
                }
            }
            cells.push(Cell {
                row: r,
                col: c,
                row_span,
                col_span,
                children: Vec::new(),
                borders: child
                    .get("style")
                    .and_then(|s| s.get("borders"))
                    .and_then(|b| serde_json::from_value(b.clone()).ok()),
            });
        }
        let index = owner[r][c];
        let span = &cells[index];
        let inner = (widths[span.col..span.col + span.col_span]
            .iter()
            .sum::<f32>()
            - 2.0 * pad)
            .max(0.0);
        if let Some(item) = build_child(fonts, page_height, child, inner, grid.height, data, ctx) {
            cells[index].children.push(item);
        }
    }

    //------------------------------------------------------------------
    // Chiều cao hàng
    //------------------------------------------------------------------
    let need = |cell: &Cell| {
        if cell.children.is_empty() {
            0.0
        } else {
            cell.children.iter().map(|(_, h)| h).sum::<f32>() + 2.0 * pad
        }
    };
    for cell in cells.iter().filter(|c| c.row_span == 1) {
        heights[cell.row] = heights[cell.row].max(need(cell));
    }
    for cell in cells.iter().filter(|c| c.row_span > 1) {
        let end = cell.row + cell.row_span;
        let have: f32 = heights[cell.row..end].iter().sum();
        heights[end - 1] += (need(cell) - have).max(0.0);
    }

    //------------------------------------------------------------------
    // Vẽ từng nhóm hàng
    //------------------------------------------------------------------
    let left = |col: usize| grid.x + widths[..col].iter().sum::<f32>();
    let border =
        style.border_width.unwrap_or(0.0) > 0.0 && style.border_style.as_deref() != Some("none");
    let own_edges = (style.borders.is_some() || cells.iter().any(|c| c.borders.is_some())).then(|| {
        let at = |sizes: &[f32], i: usize| units_of(sizes[..i].iter().sum());
        let mut boxes: Vec<EdgeCell> = cells
            .iter()
            .map(|c| EdgeCell {
                x1: at(&widths, c.col),
                y1: at(&heights, c.row),
                x2: at(&widths, c.col + c.col_span),
                y2: at(&heights, c.row + c.row_span),
                borders: c.borders.as_ref(),
            })
            .collect();
        // Ô trống vẫn có viền chung.
        for r in 0..rows {
            for c in (0..cols).filter(|c| owner[r][*c] == usize::MAX) {
                let (x1, y1, x2, y2) = (at(&widths, c), at(&heights, r), at(&widths, c + 1), at(&heights, r + 1));
                boxes.push(EdgeCell { x1, y1, x2, y2, borders: None });
            }
        }
        edges::resolve(&boxes, &edges::base_stroke(&style), style.borders.as_ref())
    });
    let mut units = Vec::new();
    let mut first = 0;
    while first < rows {
        let mut end = first + 1;
        while let Some(more) = cells
            .iter()
            .filter(|c| c.row >= first && c.row < end)
            .map(|c| c.row + c.row_span)
            .max()
            .filter(|&bottom| bottom > end)
        {
            end = more;
        }
        let top = |row: usize| heights[first..row].iter().sum::<f32>();
        let height = top(end);
        let mut items = Vec::new();

        if is_filled(style.background_color.as_deref()) {
            items.push(rect(
                grid.x,
                0.0,
                widths.iter().sum(),
                height,
                style.background_color.clone(),
            ));
        }

        let inside = |c: &&Cell| c.row >= first && c.row < end;
        let mut contents = Vec::new();
        for cell in cells.iter().filter(inside) {
            let x = left(cell.col);
            let y = top(cell.row);
            let w: f32 = widths[cell.col..cell.col + cell.col_span].iter().sum();
            let h: f32 = heights[cell.row..cell.row + cell.row_span].iter().sum();
            let first_style = cell.children.first().and_then(|(item, _)| item.style());
            let free = h - need(cell);
            let mut at = y
                + pad
                + match first_style.and_then(|s| s.vertical_align.as_deref()) {
                    Some("middle") => free / 2.0,
                    Some("bottom") => free,
                    _ => 0.0,
                };
            for (i, (child, child_height)) in cell.children.iter().enumerate() {
                let mut child = child.clone();
                let align = child.style().and_then(|s| s.text_align.clone());
                if let PageItem::Text { element, .. } = &mut child {
                    // Màu nền của chữ đầu tiên là màu nền của cả ô.
                    if i == 0 {
                        if let Some(s) = element.style.as_mut() {
                            if is_filled(s.background_color.as_deref()) {
                                items.push(rect(x, y, w, h, s.background_color.take()));
                            }
                        }
                    }
                }
                let room = w - 2.0 * pad - child.width();
                let dx = match align.as_deref() {
                    Some("center") => room / 2.0,
                    Some("right") => room,
                    _ => 0.0,
                };
                child.move_to(x + pad + dx, at);
                at += child_height;
                contents.push(child);
            }
        }

        if let Some(all) = &own_edges {
            let (from, to) = (units_of(heights[..first].iter().sum()), units_of(heights[..end].iter().sum()));
            let mine = all.iter().filter(|s| {
                if s.vertical { s.from >= from - 5 && s.to <= to + 5 } else { s.at >= from - 5 && s.at <= to + 5 }
            });
            for s in edges::join(mine.cloned().collect()) {
                let px = |v: i32| v as f32 / 100.0;
                let stroke = ElementStyle {
                    border_width: Some(s.stroke.width),
                    border_color: Some(s.stroke.color),
                    border_style: Some(s.stroke.style),
                    ..Default::default()
                };
                let (x, y) = if s.vertical { (s.at, s.from - from) } else { (s.from, s.at - from) };
                items.push(line(grid.x + px(x), px(y), px(s.to - s.from), s.vertical, &stroke));
            }
        } else if border {
            for r in first..=end {
                let edge = |c: usize| {
                    r == first
                        || r == end
                        || owner[r - 1][c] == usize::MAX
                        || owner[r - 1][c] != owner[r][c]
                };
                let mut c = 0;
                while c < cols {
                    let start = c;
                    while c < cols && edge(c) {
                        c += 1;
                    }
                    if c > start {
                        items.push(line(
                            left(start),
                            top(r),
                            widths[start..c].iter().sum(),
                            false,
                            &style,
                        ));
                    } else {
                        c += 1;
                    }
                }
            }
            for r in first..end {
                for c in 0..=cols {
                    if c == 0
                        || c == cols
                        || owner[r][c] == usize::MAX
                        || owner[r][c - 1] != owner[r][c]
                    {
                        items.push(line(left(c), top(r), heights[r], true, &style));
                    }
                }
            }
        }
        items.extend(contents);
        units.push(GridUnit { height, items });
        first = end;
    }
    GridLayout {
        units,
        visible: true,
    }
}

/// Đối tượng con đã dàn chữ, kèm chiều cao. Ẩn theo điều kiện, hoặc là loại không
/// đặt được trong ô (bảng, Grid) thì `None`.
fn build_child(
    fonts: &PdfFonts,
    page_height: f32,
    child: &Value,
    inner: f32,
    grid_height: f32,
    data: &Value,
    ctx: &FormatterContext,
) -> Option<(PageItem, f32)> {
    let mut json = child.as_object()?.clone();
    let kind = json.get("type")?.as_str()?.to_string();
    if !matches!(kind.as_str(), "text" | "image" | "line" | "rect" | "circle") {
        return None;
    }
    let is_text = kind == "text";
    let width = if is_text {
        inner
    } else {
        to_px(json.get("width"), inner)
            .unwrap_or(inner)
            .clamp(0.0, inner)
    };
    let height = to_px(json.get("height"), grid_height)
        .unwrap_or(DEFAULT_CHILD_HEIGHT)
        .max(0.0);
    let auto = is_text && json.get("autoHeight") != Some(&Value::Bool(false));
    json.insert("x".into(), 0.0.into());
    json.insert("y".into(), 0.0.into());
    json.insert("width".into(), width.into());
    json.insert("height".into(), height.into());
    json.insert("autoHeight".into(), auto.into());
    if !json.get("content").is_some_and(Value::is_string) {
        json.insert("content".into(), "".into());
    }
    if !json.get("style").is_some_and(Value::is_object) {
        json.insert("style".into(), Value::Object(Default::default()));
    }

    let element: Element = serde_json::from_value(Value::Object(json)).ok()?;
    let item = LayoutBuilder::build_item(fonts, page_height, &element, data, ctx);
    if !item.visible() {
        return None;
    }
    let height = item.height();
    Some((item, height))
}
