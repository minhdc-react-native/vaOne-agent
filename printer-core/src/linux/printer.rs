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
