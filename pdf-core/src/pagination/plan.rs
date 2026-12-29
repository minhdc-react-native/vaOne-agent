//! Xếp các đối tượng vào trang. Bản song song của `pdf/plan.ts` trong
//! ai-print-template-designer, hai bên phải cho cùng kết quả: cả hai chạy chung
//! bộ ca thử `plan.cases.json`.
//!
//! Mỗi đối tượng bám theo những đối tượng nằm NGAY TRÊN nó trong thiết kế, nên
//! hai cột cạnh nhau không đẩy nhau.
use crate::models::FlowMargins;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

const EPS: f32 = 0.5;
/// Lệch nhau không quá mức này thì coi là cùng một hàng.
const SAME_ROW: f32 = 2.0;

#[derive(Debug, Clone, Deserialize)]
pub struct PlanItem {
    /// Khung trong thiết kế.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Chiều cao thật khi in.
    pub actual: f32,
    /// Chiều cao từng dòng của bảng, từng hàng của Grid: được phép tách sang
    /// trang khác giữa hai dòng.
    #[serde(default)]
    pub rows: Option<Vec<f32>>,
    /// Tiêu đề bảng, lặp lại ở mỗi trang.
    #[serde(default)]
    pub header: f32,
    /// Chữ, bảng, Grid: đối tượng đặt lấn vào nửa dưới vẫn được coi là nằm dưới nó.
    #[serde(default)]
    pub content: bool,
    pub visible: bool,
    /// In đúng vị trí thiết kế, không ảnh hưởng đối tượng khác.
    pub fixed: bool,
    /// Trôi theo phần phía trên nhưng không đẩy phần khác và không bị tách trang
    /// (bảng bật "Cố định vị trí").
    #[serde(default)]
    pub floating: bool,
    /// Các đối tượng cùng nhóm được giữ trên một trang.
    #[serde(default)]
    pub group: Option<String>,
}

/// Một phần của đối tượng trên một trang; `from..to` là các dòng thuộc phần đó.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Slot {
    pub page: usize,
    pub y: f32,
    pub from: usize,
    pub to: usize,
}

#[derive(Debug, Clone, Copy)]
struct At {
    page: usize,
    y: f32,
}

impl At {
    fn is_after(&self, other: &At) -> bool {
        self.page > other.page || (self.page == other.page && self.y > other.y)
    }
}

fn is_later(at: At, than: Option<At>) -> bool {
    than.map_or(true, |other| at.is_after(&other))
}

fn overlap_x(a: &PlanItem, b: &PlanItem) -> bool {
    (a.x + a.width).min(b.x + b.width) - a.x.max(b.x) > SAME_ROW
}

/// `e` đứng sau `p` theo thứ tự Y; trả về true nếu `e` nằm dưới `p`.
fn is_below(e: &PlanItem, p: &PlanItem) -> bool {
    if p.y + p.height <= e.y + EPS {
        return true;
    }
    let half = p.height / 2.0;
    let near = if p.rows.is_some() {
        half.min(24.0)
    } else {
        half
    };
    p.content && overlap_x(e, p) && e.y >= p.y + near
}

/// Chữ, ảnh, hình đặt cùng một hàng thì đi cùng nhau khi sang trang.
fn groups_of(items: &[PlanItem]) -> Vec<Option<String>> {
    fn close(row: &mut Vec<usize>, out: &mut [Option<String>]) {
        if row.len() > 1 {
            let name = format!("row:{}", row[0]);
            for &i in row.iter() {
                out[i] = Some(name.clone());
            }
        }
        row.clear();
    }

    let mut out: Vec<Option<String>> = items
        .iter()
        .map(|i| {
            i.group
                .clone()
                .filter(|g| i.visible && !i.fixed && !i.floating && !g.is_empty())
        })
        .collect();
    let mut row = Vec::new();
    for (i, e) in items.iter().enumerate() {
        if !e.visible || e.fixed || e.rows.is_some() || out[i].is_some() {
            continue;
        }
        if row
            .first()
            .is_some_and(|&first: &usize| e.y - items[first].y > SAME_ROW)
        {
            close(&mut row, &mut out);
        }
        row.push(i);
    }
    close(&mut row, &mut out);
    out
}

/// `items` đã xếp theo Y. Kết quả: các phần của từng đối tượng, đối tượng ẩn thì
/// không có phần nào.
pub fn plan_pages(
    items: &[PlanItem],
    page_height: f32,
    continuous: bool,
    margins: FlowMargins,
) -> Vec<Vec<Slot>> {
    let groups = groups_of(items);
    let mut moved = HashSet::new();
    loop {
        match run(
            items,
            &groups,
            &moved,
            margins.top,
            page_height - margins.bottom,
            continuous,
        ) {
            Ok(slots) => return slots,
            Err(group) => {
                moved.insert(group);
            }
        }
    }
}

/// `Err` là tên nhóm bị tách, cần đưa cả nhóm sang trang mới.
fn run(
    items: &[PlanItem],
    groups: &[Option<String>],
    moved: &HashSet<String>,
    top: f32,
    limit: f32,
    continuous: bool,
) -> Result<Vec<Vec<Slot>>, String> {
    let mut slots: Vec<Vec<Slot>> = Vec::with_capacity(items.len());
    let mut placed: Vec<Option<(At, At)>> = Vec::with_capacity(items.len());
    let mut used = HashSet::<usize>::new();
    let mut group_page = HashMap::<&str, usize>::new();
    let mut last = 0;
    let can_break = |at: At, used: &HashSet<usize>| {
        !continuous && used.contains(&at.page) && !(at.page > 0 && at.y <= top + EPS)
    };
    let is_low = |at: At, used: &HashSet<usize>| !used.contains(&at.page) && at.y > top + EPS;
    let next = |at: At| At {
        page: at.page + 1,
        y: top,
    };

    for (i, e) in items.iter().enumerate() {
        let rows = e.rows.as_deref().unwrap_or(&[]);
        if e.fixed {
            let mut mine = Vec::new();
            if e.visible {
                used.insert(last);
                mine.push(Slot {
                    page: last,
                    y: e.y,
                    from: 0,
                    to: rows.len(),
                });
            }
            slots.push(mine);
            placed.push(None);
            continue;
        }

        let mut above = Vec::<usize>::new();
        let mut beside: Option<At> = None;
        let mut inside: Option<At> = None;
        for j in 0..i {
            let Some((start, _)) = placed[j] else {
                continue;
            };
            if is_below(e, &items[j]) {
                above.push(j);
                continue;
            }
            let at = At {
                page: start.page,
                y: start.y + e.y - items[j].y,
            };
            if is_later(at, beside) {
                beside = Some(at);
            }
            if overlap_x(e, &items[j]) && is_later(start, inside) {
                inside = Some(start);
            }
        }

        let mut below: Option<At> = None;
        let mut base: Option<At> = None;
        for (a, &j) in above.iter().enumerate().rev() {
            // Đã có đối tượng khác nằm giữa thì bám theo đối tượng ở giữa đó.
            if above[a + 1..]
                .iter()
                .rev()
                .any(|&b| is_below(&items[b], &items[j]))
            {
                continue;
            }
            let Some((_, end)) = placed[j] else {
                continue;
            };
            let at = At {
                page: end.page,
                y: end.y + e.y - (items[j].y + items[j].height),
            };
            if is_later(at, below) {
                below = Some(at);
                base = Some(end);
            }
        }

        // Khung hoặc đối tượng cùng hàng đã sang trang mới thì đi theo nó.
        let follow = beside.filter(|s| below.map_or(true, |b| s.page > b.page));
        let mut at = follow.or(below).unwrap_or(At { page: 0, y: e.y });

        if !e.visible && e.floating {
            placed.push(None);
            slots.push(Vec::new());
            continue;
        }
        if !e.visible {
            // Đối tượng ẩn trả lại chỗ của nó cùng khoảng cách phía trên, nhưng
            // không kéo phần dưới ra khỏi khung bao ngoài.
            let end = base.filter(|b| {
                follow.is_none() && !inside.is_some_and(|s| s.page == b.page && s.y > b.y)
            });
            placed.push(Some((at, end.unwrap_or(at))));
            slots.push(Vec::new());
            continue;
        }

        if e.floating {
            if at.y + e.actual > limit && e.actual <= limit - top && can_break(at, &used) {
                at = next(at);
            }
            used.insert(at.page);
            slots.push(vec![Slot {
                page: at.page,
                y: at.y,
                from: 0,
                to: rows.len(),
            }]);
            placed.push(None);
            continue;
        }

        let group = groups[i].as_deref();
        if group.is_some_and(|g| moved.contains(g) && !group_page.contains_key(g))
            && can_break(at, &used)
        {
            at = next(at);
        }

        let mut mine = Vec::new();
        let mut height = if rows.is_empty() { e.actual } else { e.header };
        if rows.is_empty() {
            if at.y + height > limit && can_break(at, &used) {
                at = next(at);
            }
            mine.push(Slot {
                page: at.page,
                y: at.y,
                from: 0,
                to: 0,
            });
        } else {
            let mut from = 0;
            for (r, row) in rows.iter().enumerate() {
                if !continuous
                    && at.y + height + row > limit
                    && (r > from || can_break(at, &used) || is_low(at, &used))
                {
                    if r > from {
                        mine.push(Slot {
                            page: at.page,
                            y: at.y,
                            from,
                            to: r,
                        });
                    }
                    // Trang còn trống thì chỉ cần kéo bảng lên đầu trang đó.
                    at = if r > from || used.contains(&at.page) {
                        next(at)
                    } else {
                        At { y: top, ..at }
                    };
                    height = e.header;
                    from = r;
                }
                height += row;
            }
            mine.push(Slot {
                page: at.page,
                y: at.y,
                from,
                to: rows.len(),
            });
        }

        if let Some(group) = group {
            let first = *group_page.entry(group).or_insert(mine[0].page);
            let whole = if rows.is_empty() {
                height
            } else {
                e.header + rows.iter().sum::<f32>()
            };
            if at.page != first && whole <= limit - top && !moved.contains(group) {
                return Err(group.to_string());
            }
        }
        used.extend(mine.iter().map(|s| s.page));
        last = last.max(at.page);
        placed.push(Some((
            At {
                page: mine[0].page,
                y: mine[0].y,
            },
            At {
                page: at.page,
                y: at.y + height,
            },
        )));
        slots.push(mine);
    }
    Ok(slots)
}
