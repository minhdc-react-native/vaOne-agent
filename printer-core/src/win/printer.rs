use super::gdi::GdiPrinter;
use super::printer_status::get_printer_status;
use crate::paper::{AUTO_PAPER, Paper, no_page_error, parse_page_ranges, place_page};
use crate::escpos::GrayPage;
use crate::{PDFIUM_PATH, PrintOptions, PrinterError, PrinterInfo, Result};
use pdfium_render::prelude::*;
use std::ptr::null_mut;

use windows::{
    Win32::Graphics::Printing::{
        AbortPrinter, ClosePrinter, DOC_INFO_1W, EndDocPrinter, EnumPrintersW, GetDefaultPrinterW,
        OpenPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_2W,
        StartDocPrinterW, WritePrinter,
    },
    core::{PCWSTR, PWSTR},
};
fn pwstr_to_string(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }

    unsafe {
        let mut len = 0;

        while *ptr.0.add(len) != 0 {
            len += 1;
        }

        String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, len))
    }
}

fn get_default_printer_name() -> Option<String> {
    unsafe {
        let mut needed = 0;

        let _ = GetDefaultPrinterW(None, &mut needed);

        if needed == 0 {
            return None;
        }

        let mut buffer = vec![0u16; needed as usize];

        if GetDefaultPrinterW(Some(PWSTR(buffer.as_mut_ptr())), &mut needed).as_bool() {
            Some(String::from_utf16_lossy(
                &buffer[..needed.saturating_sub(1) as usize],
            ))
        } else {
            None
        }
    }
}

pub fn get_printers() -> Result<Vec<PrinterInfo>> {
    unsafe {
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;

        let mut needed = 0u32;
        let mut returned = 0u32;

        // lấy kích thước buffer
        EnumPrintersW(flags, None, 2, None, &mut needed, &mut returned);

        if needed == 0 {
            return Ok(Vec::new());
        }

        let mut buffer = vec![0u8; needed as usize];

        EnumPrintersW(
            flags,
            None,
            2,
            Some(buffer.as_mut_slice()),
            &mut needed,
            &mut returned,
        );
        let printers = std::slice::from_raw_parts(
            buffer.as_ptr() as *const PRINTER_INFO_2W,
            returned as usize,
        );

        let default_name = get_default_printer_name();

        let mut result = Vec::with_capacity(printers.len());

        for p in printers {
            let name = pwstr_to_string(PWSTR(p.pPrinterName.0));

            result.push(PrinterInfo {
                id: name.clone(),
                name: name.clone(),
                model: Some(pwstr_to_string(PWSTR(p.pDriverName.0))),
                location: Some(pwstr_to_string(PWSTR(p.pLocation.0))),
                uri: None,
                is_default: default_name.as_ref().map(|d| d == &name).unwrap_or(false),
            });
        }

        Ok(result)
    }
}

/// DPI tối đa khi rasterize trang PDF (GDI scale lên DPI máy in).
const MAX_RENDER_DPI: i32 = 300;

/// Chỉ một job in dùng PDFium/GDI tại một thời điểm.
static PRINT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Từ chối in khi máy in đang báo lỗi.
fn check_ready(printer_name: &str) -> Result<()> {
    let status = get_printer_status(printer_name)?;
    println!("status printer={:#?} printer_name={}", status, printer_name);

    if status.has_error {
        let message = if !status.messages.is_empty() {
            status.messages.join(", ")
        } else if !status.accepting {
            "Máy in hiện không nhận lệnh in.".to_string()
        } else {
            "Máy in đang gặp lỗi.".to_string()
        };

        return Err(PrinterError::Message(message));
    }
    Ok(())
}

/// Chỉ gọi khi đang giữ PRINT_LOCK.
fn load_pdfium() -> Result<Pdfium> {
    let pdfium_path = PDFIUM_PATH.get().ok_or_else(|| {
        PrinterError::Message("PDFium chưa được khởi tạo. Hãy gọi init_pdfium() trước.".into())
    })?;

    Pdfium::bind_to_library(pdfium_path)
        .map(Pdfium::new)
        .map_err(|e| PrinterError::Message(e.to_string()))
}

/// `pages`: chỉ số trang tính từ 0. Trang được co giãn cho vừa `width` điểm.
pub(crate) fn render_gray(pdf: &[u8], pages: &[usize], width: usize) -> Result<Vec<GrayPage>> {
    let failed = |e: PdfiumError| PrinterError::Message(e.to_string());
    let _print_guard = PRINT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pdfium = load_pdfium()?;
    let document = pdfium
        .load_pdf_from_byte_slice(pdf, None)
        .map_err(failed)?;

    pages
        .iter()
        .map(|&index| {
            let page = document.pages().get(index as u16).map_err(failed)?;
            let height = (page.height().value * width as f32 / page.width().value).ceil() as i32;
            let bitmap = page
                .render_with_config(
                    &PdfRenderConfig::new()
                        .set_target_width(width as i32)
                        .set_target_height(height),
                )
                .map_err(failed)?;
            if bitmap.width() as usize != width {
                return Err(PrinterError::Message("Không vẽ được trang PDF.".into()));
            }
            let pixels = bitmap
                .as_rgba_bytes()
                .chunks_exact(4)
                .map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8)
                .collect();
            Ok(GrayPage { width, pixels })
        })
        .collect()
}

/// Gửi nguyên các byte lệnh tới máy in, không qua bộ xử lý của driver.
pub(crate) fn print_raw(printer: Option<&str>, data: &[u8]) -> Result<()> {
    let printer = printer
        .map(str::to_owned)
        .or_else(get_default_printer_name)
        .ok_or_else(|| PrinterError::Message("Không tìm thấy máy in".into()))?;
    check_ready(&printer)?;

    let failed = |step: &str| {
        let error = windows::core::Error::from_thread();
        PrinterError::Message(format!("Không gửi được lệnh tới máy in ({step}): {error}"))
    };
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (name, mut title, mut datatype) = (wide(&printer), wide("vaOne Print"), wide("RAW"));

    unsafe {
        let mut handle = PRINTER_HANDLE::default();
        OpenPrinterW(PCWSTR(name.as_ptr()), &mut handle, None)
            .map_err(|e| PrinterError::Message(e.to_string()))?;
        let result = (|| {
            let info = DOC_INFO_1W {
                pDocName: PWSTR(title.as_mut_ptr()),
                pOutputFile: PWSTR::null(),
                pDatatype: PWSTR(datatype.as_mut_ptr()),
            };
            if StartDocPrinterW(handle, 1, &info) == 0 {
                return Err(failed("StartDoc"));
            }
            let mut sent = 0;
            while sent < data.len() {
                // Mỗi lần không quá 64 KB: có driver từ chối khối lớn hơn.
                let chunk = &data[sent..data.len().min(sent + 65_536)];
                let mut written = 0u32;
                let ok = WritePrinter(
                    handle,
                    chunk.as_ptr().cast(),
                    chunk.len() as u32,
                    &mut written,
                );
                if !ok.as_bool() || written == 0 {
                    let error = failed("Write");
                    // Bỏ cả lệnh, không để máy in ra nửa phiếu.
                    let _ = AbortPrinter(handle);
                    return Err(error);
                }
                sent += written as usize;
            }
            if !EndDocPrinter(handle).as_bool() {
                return Err(failed("EndDoc"));
            }
            Ok(())
        })();
        let _ = ClosePrinter(handle);
        result
    }
}

pub fn print_pdf(options: PrintOptions, pdf_path: &str) -> Result<i32> {
    println!("option={:#?}", options);

    let printer_name = options
        .printer
        .or_else(get_default_printer_name)
        .ok_or_else(|| PrinterError::Message("Không tìm thấy máy in".into()))?;

    check_ready(&printer_name)?;

    // PDFium không thread-safe, và mỗi job đều init/destroy thư viện.
    // Các lệnh in giờ chạy trong spawn_blocking nên có thể song song:
    // khóa để chỉ một job dùng PDFium + GDI tại một thời điểm.
    let _print_guard = PRINT_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let pdfium = load_pdfium()?;

    let document = pdfium
        .load_pdf_from_file(pdf_path, None)
        .map_err(|e| PrinterError::Message(e.to_string()))?;

    let page_count = document.pages().len() as usize;

    println!("================ PDFIUM ================");
    println!("PDF: {}", pdf_path);
    println!("Pages: {}", page_count);

    if page_count == 0 {
        return Err(PrinterError::Message("PDF không có trang nào.".into()));
    }

    // Kiểm tra dải trang TRƯỚC khi mở lệnh in: trước đây dải sai vẫn tạo
    // một job rỗng, còn dải không khớp trang nào thì "in thành công" 0 trang.
    let selected_pages = parse_page_ranges(options.page_ranges.as_deref(), page_count)?;

    if selected_pages.is_empty() {
        return Err(no_page_error());
    }

    // Khổ "auto": đặt giấy theo kích thước từng trang ngay trước khi in trang đó.
    let auto_paper = options.paper.as_deref() == Some(AUTO_PAPER);
    let fixed_paper = options.paper.as_deref().filter(|_| !auto_paper);

    let mut printer = GdiPrinter::new(&printer_name, fixed_paper, options.duplex)?;
    let mut current_paper: Option<Paper> = None;

    let (dpi_x, dpi_y) = printer.dpi();

    // Render tối đa MAX_RENDER_DPI rồi để GDI scale lên DPI máy in.
    // Bitmap 32bpp ở 600 DPI là ~139MB/trang A4 và spool không nén;
    // 300 DPI là đủ cho hóa đơn (chữ + bảng) và nhẹ hơn 4 lần.
    let render_dpi_x = dpi_x.min(MAX_RENDER_DPI);
    let render_dpi_y = dpi_y.min(MAX_RENDER_DPI);

    println!(
        "Printer DPI: {} x {}, render DPI: {} x {}",
        dpi_x, dpi_y, render_dpi_x, render_dpi_y
    );

    printer.start_document("vaOne Print")?;

    println!(
        "Selected pages: {:?}",
        selected_pages.iter().map(|p| p + 1).collect::<Vec<_>>()
    );

    let copies = options.copies.unwrap_or(1).max(1);

    for copy in 0..copies {
        println!("========== COPY {} / {} ==========", copy + 1, copies);

        for &page_index in &selected_pages {
            println!("========== PAGE {} ==========", page_index + 1);

            let page = document
                .pages()
                .get(page_index as u16)
                .map_err(|e| PrinterError::Message(e.to_string()))?;

            let page_width_pt = page.width().value;
            let page_height_pt = page.height().value;

            println!("PDF size: {:.2} x {:.2} pt", page_width_pt, page_height_pt);

            let width_px = (page_width_pt * render_dpi_x as f32 / 72.0).round() as i32;

            let height_px = (page_height_pt * render_dpi_y as f32 / 72.0).round() as i32;

            // Kích thước thật trên giấy theo DPI máy in.
            let dest_width = (page_width_pt * dpi_x as f32 / 72.0).round() as i32;

            let dest_height = (page_height_pt * dpi_y as f32 / 72.0).round() as i32;

            let bitmap = page
                .render_with_config(
                    &PdfRenderConfig::new()
                        .set_target_width(width_px)
                        .set_target_height(height_px)
                        .set_reverse_byte_order(true),
                )
                .map_err(|e| PrinterError::Message(e.to_string()))?;

            let dest = if auto_paper {
                let paper = Paper::from_points(page_width_pt, page_height_pt);
                if current_paper.as_ref() != Some(&paper) {
                    printer.set_paper(&paper)?;
                    current_paper = Some(paper);
                }
                place_page((dest_width, dest_height), &printer.print_area())
            } else {
                (0, 0, dest_width, dest_height)
            };

            printer.start_page()?;

            printer.print_bitmap_scaled(&bitmap, dest)?;

            printer.end_page()?;
        }
    }

    printer.end_document()?;

    println!("========================================");

    Ok(0)
}
