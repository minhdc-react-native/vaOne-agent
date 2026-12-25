use crate::{PrintOptions, PrinterError, PrinterInfo, Result};

pub fn get_printers() -> Result<Vec<PrinterInfo>> {
    Ok(vec![])
}

/// Chưa hỗ trợ in trên Linux. Trước đây hàm này không tồn tại nên crate
/// không biên dịch được trên Linux (lib.rs gọi linux::print_pdf).
pub fn print_pdf(_options: PrintOptions, _pdf_path: &str) -> Result<i32> {
    Err(PrinterError::Message(
        "Chưa hỗ trợ in trên Linux.".into(),
    ))
}

pub(crate) fn render_gray(
    _pdf: &[u8],
    _pages: &[usize],
    _width: usize,
) -> Result<Vec<crate::escpos::GrayPage>> {
    Err(PrinterError::Message("Chưa hỗ trợ in trên Linux.".into()))
}

pub(crate) fn print_raw(_printer: Option<&str>, _data: &[u8]) -> Result<()> {
    Err(PrinterError::Message("Chưa hỗ trợ in trên Linux.".into()))
}
