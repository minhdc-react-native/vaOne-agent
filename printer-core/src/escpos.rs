//! In thẳng máy in nhiệt bằng lệnh ESC/POS: trang PDF được đổi thành ảnh đen
//! trắng nên giữ nguyên mẫu in và tiếng Việt, không phụ thuộc font của máy in.

use crate::{PrintOptions, PrinterError, Result, paper::parse_page_ranges};

/// Trang PDF đã vẽ thành ảnh xám, mỗi điểm một byte (0 đen, 255 trắng).
pub(crate) struct GrayPage {
    pub width: usize,
    pub pixels: Vec<u8>,
}

/// Số điểm ngang của đầu in 80 mm và 58 mm phổ biến.
const DOTS_RANGE: std::ops::RangeInclusive<u32> = 200..=1000;
/// Máy in rẻ tiền có bộ đệm nhỏ: gửi ảnh thành từng dải.
const BAND_ROWS: usize = 128;
/// Điểm tối hơn mức này được in đen. Không trộn điểm vì làm chữ bị rỗ.
const BLACK_BELOW: u8 = 160;
/// Chừa lại sau dòng cuối (khoảng 3 mm).
const TAIL_ROWS: usize = 24;

const INIT: &[u8] = b"\x1b@";
/// Đẩy giấy qua dao cắt rồi cắt.
const CUT: &[u8] = b"\x1dV\x42\x03";
/// Máy không có dao: đẩy giấy lên để xé tay.
const FEED: &[u8] = b"\x1bd\x04";
/// Xung mở két ở chân 2 rồi chân 5: tùy hãng két nối một trong hai chân.
const OPEN_DRAWER: &[u8] = b"\x1b@\x1bp\x00\x19\xfa\x1bp\x01\x19\xfa";

/// In PDF ra máy in nhiệt. `dots`: số điểm ngang của đầu in (576 với khổ 80 mm).
pub fn print_escpos(options: &PrintOptions, pdf: &[u8], dots: u32, cut: bool) -> Result<()> {
    if !DOTS_RANGE.contains(&dots) {
        return Err(PrinterError::Message("Độ rộng đầu in không hợp lệ.".into()));
    }
    let page_count = crate::pdf_papers(pdf)?.len();
    let selected = parse_page_ranges(options.page_ranges.as_deref(), page_count)?;
    if selected.is_empty() {
        return Err(crate::paper::no_page_error());
    }
    // Lệnh trong ảnh tính theo byte (8 điểm).
    let pages = platform::render_gray(pdf, &selected, dots as usize / 8 * 8)?;
    let mut once = Vec::new();
    for page in &pages {
        encode_page(page, cut, &mut once);
    }
    let copies = options.copies.unwrap_or(1).max(1) as usize;
    platform::print_raw(options.printer.as_deref(), &once.repeat(copies))
}

/// Mở két tiền nối với máy in.
pub fn open_drawer(printer: Option<&str>) -> Result<()> {
    platform::print_raw(printer, OPEN_DRAWER)
}

fn encode_page(page: &GrayPage, cut: bool, out: &mut Vec<u8>) {
    let is_black = |p: &u8| *p < BLACK_BELOW;
    let rows: Vec<&[u8]> = page.pixels.chunks_exact(page.width).collect();
    // Bỏ khoảng trắng cuối phiếu cho đỡ tốn giấy.
    let used = rows
        .iter()
        .rposition(|row| row.iter().any(is_black))
        .map_or(0, |last| (last + 1 + TAIL_ROWS).min(rows.len()));

    out.extend_from_slice(INIT);
    for band in rows[..used].chunks(BAND_ROWS) {
        // GS v 0: in ảnh, rộng tính bằng byte, cao tính bằng dòng.
        out.extend_from_slice(b"\x1dv0\x00");
        out.extend_from_slice(&((page.width / 8) as u16).to_le_bytes());
        out.extend_from_slice(&(band.len() as u16).to_le_bytes());
        for row in band {
            out.extend(row.chunks_exact(8).map(|bits| {
                bits.iter()
                    .fold(0u8, |byte, p| byte << 1 | is_black(p) as u8)
            }));
        }
    }
    out.extend_from_slice(if cut { CUT } else { FEED });
}

#[cfg(target_os = "macos")]
use crate::macos as platform;
#[cfg(target_os = "windows")]
use crate::win as platform;
#[cfg(target_os = "linux")]
use crate::linux as platform;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_bands_and_drops_blank_tail() {
        let mut pixels = vec![255u8; 16 * 400];
        pixels[0] = 0; // dòng 0, điểm đầu
        pixels[16 * 150 + 15] = 0; // dòng 150, điểm cuối
        let mut out = Vec::new();
        encode_page(&GrayPage { width: 16, pixels }, true, &mut out);

        assert!(out.starts_with(b"\x1b@\x1dv0\x00\x02\x00\x80\x00\x80\x00"));
        // 151 dòng có mực + 24 dòng chừa = 175 = dải 128 + dải 47
        let second = 2 + 8 + 128 * 2;
        assert_eq!(&out[second..second + 8], b"\x1dv0\x00\x02\x00\x2f\x00");
        assert_eq!(out[second + 8 + (150 - 128) * 2 + 1], 1);
        assert_eq!(out.len(), second + 8 + 47 * 2 + CUT.len());
        assert!(out.ends_with(CUT));
    }

    #[test]
    fn blank_page_only_feeds() {
        let mut out = Vec::new();
        let page = GrayPage { width: 8, pixels: vec![255; 80] };
        encode_page(&page, false, &mut out);
        assert_eq!(out, [INIT, FEED].concat());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn renders_pdf_page_right_side_up() {
        // Trang 72x144 pt, ô đen 36x36 pt ở góc trên bên trái.
        let pdf = tests_pdf("0 g 0 108 36 36 re f");
        let page = &crate::macos::render_gray(&pdf, &[0], 80).unwrap()[0];
        assert_eq!((page.width, page.pixels.len()), (80, 80 * 160));
        let at = |x: usize, y: usize| page.pixels[y * 80 + x];
        assert_eq!((at(5, 5), at(75, 5), at(5, 155)), (0, 255, 255));
    }

    #[cfg(target_os = "macos")]
    fn tests_pdf(content: &str) -> Vec<u8> {
        let objects = [
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 72 144]/Contents 4 0 R>>".into(),
            format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf += &format!("{} 0 obj{object}endobj\n", i + 1);
        }
        let xref = pdf.len();
        pdf += "xref\n0 5\n0000000000 65535 f \n";
        for offset in offsets {
            pdf += &format!("{offset:010} 00000 n \n");
        }
        pdf += &format!("trailer<</Size 5/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF");
        pdf.into_bytes()
    }
}
