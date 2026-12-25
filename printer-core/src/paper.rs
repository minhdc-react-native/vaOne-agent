//! Nhận diện khổ giấy theo kích thước thật của từng trang PDF.

use crate::{PrintOptions, PrinterError, Result};
use lopdf::{Dictionary, Document, Object};
use serde::Serialize;

/// Giá trị `PrintOptions.paper` để tự chọn khổ giấy theo từng trang PDF.
pub const AUTO_PAPER: &str = "auto";

/// Sai số cho phép khi so với khổ chuẩn (mm).
const TOLERANCE_MM: f32 = 2.0;

/// (tên, rộng, cao) ở hướng dọc, mm.
const STANDARD_PAPERS: &[(&str, f32, f32)] = &[
    ("A2", 420.0, 594.0),
    ("A3", 297.0, 420.0),
    ("A4", 210.0, 297.0),
    ("A5", 148.0, 210.0),
    ("A6", 105.0, 148.0),
    ("Letter", 215.9, 279.4),
    ("Legal", 215.9, 355.6),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paper {
    /// None: khổ riêng (giấy cuộn K80/K58, tem...).
    pub name: Option<&'static str>,
    /// Kích thước trang như đang hiển thị, đã làm tròn.
    pub width_mm: u32,
    pub height_mm: u32,
    /// Chỉ có nghĩa với khổ chuẩn. Khổ riêng luôn false: phiếu K80 ngắn có
    /// chiều rộng lớn hơn chiều cao nhưng không được xoay.
    pub landscape: bool,
}

impl Paper {
    pub fn from_points(width: f32, height: f32) -> Self {
        let mm = |pt: f32| pt * 25.4 / 72.0;
        let (w, h) = (mm(width), mm(height));
        let near = |a: f32, b: f32| (a - b).abs() <= TOLERANCE_MM;

        let standard = STANDARD_PAPERS.iter().find_map(|&(name, pw, ph)| {
            if near(w, pw) && near(h, ph) {
                Some((name, false))
            } else if near(w, ph) && near(h, pw) {
                Some((name, true))
            } else {
                None
            }
        });

        Self {
            name: standard.map(|s| s.0),
            width_mm: w.round() as u32,
            height_mm: h.round() as u32,
            landscape: standard.is_some_and(|s| s.1),
        }
    }

    /// Tên khổ giấy theo cú pháp `media` của CUPS.
    fn media(&self) -> String {
        match self.name {
            Some(name) => name.to_string(),
            None => format!("Custom.{}x{}mm", self.width_mm, self.height_mm),
        }
    }
}

/// Khổ giấy của từng trang trong file PDF.
pub fn pdf_papers(pdf: &[u8]) -> Result<Vec<Paper>> {
    let invalid = |e: String| PrinterError::Message(format!("Không đọc được file PDF: {e}"));
    let document = Document::load_mem(pdf).map_err(|e| invalid(e.to_string()))?;

    let papers = document
        .get_pages()
        .values()
        .map(|&id| page_paper(&document, id))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("trang không có kích thước".into()))?;

    if papers.is_empty() {
        return Err(PrinterError::Message("PDF không có trang nào.".into()));
    }
    Ok(papers)
}

fn page_paper(document: &Document, id: lopdf::ObjectId) -> Option<Paper> {
    let page = document.get_dictionary(id).ok()?;
    let media = page_box(document, page, b"MediaBox")?;
    // Trình xem PDF hiển thị phần giao của CropBox và MediaBox.
    let shown = page_box(document, page, b"CropBox")
        .map(|crop| {
            [
                crop[0].max(media[0]),
                crop[1].max(media[1]),
                crop[2].min(media[2]),
                crop[3].min(media[3]),
            ]
        })
        .filter(|b| b[2] > b[0] && b[3] > b[1])
        .unwrap_or(media);

    let (width, height) = (shown[2] - shown[0], shown[3] - shown[1]);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let rotate = inherited(document, page, b"Rotate")
        .and_then(|r| r.as_i64().ok())
        .unwrap_or(0);
    Some(if rotate.rem_euclid(180) == 90 {
        Paper::from_points(height, width)
    } else {
        Paper::from_points(width, height)
    })
}

/// Thuộc tính của trang, có thể khai báo ở nút cha trong cây trang.
fn inherited<'a>(document: &'a Document, page: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    let mut node = page;
    // Giới hạn độ sâu: file hỏng có thể có cây trang vòng lặp.
    for _ in 0..64 {
        if let Ok(value) = node.get(key) {
            return document.dereference(value).ok().map(|(_, value)| value);
        }
        let parent = node.get(b"Parent").ok()?;
        node = document.dereference(parent).ok()?.1.as_dict().ok()?;
    }
    None
}

/// [trái, dưới, phải, trên]
fn page_box(document: &Document, page: &Dictionary, key: &[u8]) -> Option<[f32; 4]> {
    let values = inherited(document, page, key)?.as_array().ok()?;
    let v = values
        .iter()
        .map(|v| document.dereference(v).ok()?.1.as_float().ok())
        .collect::<Option<Vec<f32>>>()?;
    let [a, b, c, d] = v[..] else { return None };
    Some([a.min(c), b.min(d), a.max(c), b.max(d)])
}

/// Chia lệnh in tự chọn khổ thành các lệnh con, mỗi lệnh chỉ một khổ giấy
/// (CUPS chỉ nhận một khổ cho cả lệnh in). Thường chỉ có đúng một lệnh.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn split_by_paper(
    options: &PrintOptions,
    papers: &[Paper],
) -> Result<Vec<PrintOptions>> {
    let selected = parse_page_ranges(options.page_ranges.as_deref(), papers.len())?;
    let mut groups: Vec<(&Paper, Vec<usize>)> = Vec::new();
    for page in selected {
        match groups.last_mut() {
            Some((paper, pages)) if **paper == papers[page] => pages.push(page),
            _ => groups.push((&papers[page], vec![page])),
        }
    }
    if groups.is_empty() {
        return Err(no_page_error());
    }

    let job = |paper: &Paper| PrintOptions {
        paper: Some(paper.media()),
        landscape: paper.name.map(|_| paper.landscape),
        ..options.clone()
    };
    if let [(paper, _)] = groups[..] {
        return Ok(vec![job(paper)]);
    }

    // Nhiều khổ: in trọn từng bản rồi mới tới bản kế tiếp.
    let copies = options.copies.unwrap_or(1).max(1);
    Ok((0..copies)
        .flat_map(|_| &groups)
        .map(|(paper, pages)| PrintOptions {
            copies: Some(1),
            page_ranges: Some(
                pages
                    .iter()
                    .map(|p| (p + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ..job(paper)
        })
        .collect())
}

pub(crate) fn no_page_error() -> PrinterError {
    PrinterError::Message("Dải trang không khớp trang nào trong PDF.".into())
}

/// Vùng in trên giấy của máy in, đơn vị pixel theo DPI máy in.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct PrintArea {
    pub dpi: (i32, i32),
    pub physical: (i32, i32),
    pub printable: (i32, i32),
    /// Lề không in được ở góc trên bên trái.
    pub offset: (i32, i32),
}

/// Vị trí (x, y, rộng, cao) đặt trang lên giấy. Giấy đủ lớn thì in đúng kích
/// thước thật; máy in không nhận khổ yêu cầu (giấy nhỏ hơn trang) thì thu nhỏ
/// cho vừa để không mất nội dung.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn place_page(page: (i32, i32), area: &PrintArea) -> (i32, i32, i32, i32) {
    let tolerance = |dpi: i32| (TOLERANCE_MM * dpi as f32 / 25.4) as i32;
    if page.0 <= area.physical.0 + tolerance(area.dpi.0)
        && page.1 <= area.physical.1 + tolerance(area.dpi.1)
    {
        return (-area.offset.0, -area.offset.1, page.0, page.1);
    }
    let scale = (area.printable.0 as f32 / page.0 as f32)
        .min(area.printable.1 as f32 / page.1 as f32)
        .min(1.0);
    let scaled = |v: i32| ((v as f32 * scale).round() as i32).max(1);
    (0, 0, scaled(page.0), scaled(page.1))
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
pub(crate) fn parse_page_ranges(
    page_ranges: Option<&str>,
    page_count: usize,
) -> Result<Vec<usize>> {
    let Some(page_ranges) = page_ranges else {
        return Ok((0..page_count).collect());
    };

    let mut pages = Vec::new();

    for part in page_ranges.split(',') {
        let part = part.trim();

        if part.is_empty() {
            continue;
        }

        if let Some((start, end)) = part.split_once('-') {
            let start: usize = start
                .trim()
                .parse()
                .map_err(|_| PrinterError::Message(format!("Invalid page range: {}", part)))?;

            let end: usize = end
                .trim()
                .parse()
                .map_err(|_| PrinterError::Message(format!("Invalid page range: {}", part)))?;

            if start == 0 || end == 0 || start > end {
                return Err(PrinterError::Message(format!(
                    "Invalid page range: {}",
                    part
                )));
            }

            if start > page_count {
                continue;
            }

            let end = end.min(page_count);

            for page in start..=end {
                pages.push(page - 1);
            }
        } else {
            let page: usize = part
                .parse()
                .map_err(|_| PrinterError::Message(format!("Invalid page number: {}", part)))?;

            if page == 0 {
                return Err(PrinterError::Message(format!(
                    "Invalid page number: {}",
                    part
                )));
            }

            if page <= page_count {
                pages.push(page - 1);
            }
        }
    }

    pages.sort_unstable();
    pages.dedup();

    Ok(pages)
}

#[cfg(test)]
#[path = "paper_tests.rs"]
mod tests;
