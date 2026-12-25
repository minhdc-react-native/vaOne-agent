mod error;
mod escpos;
mod model;
mod paper;
mod state;
pub use error::*;
pub use escpos::{open_drawer, print_escpos};
pub use model::*;
pub use paper::{AUTO_PAPER, Paper, pdf_papers};
pub use state::init_pdfium;
pub use state::*;

#[cfg(target_os = "windows")]
mod win;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;
pub fn get_printers() -> Result<Vec<PrinterInfo>> {
    #[cfg(target_os = "windows")]
    {
        return win::get_printers();
    }

    #[cfg(target_os = "macos")]
    {
        return macos::get_printers();
    }

    #[cfg(target_os = "linux")]
    {
        return linux::get_printers();
    }

    #[allow(unreachable_code)]
    Err(PrinterError::Message("Unsupported platform".into()))
}

pub fn print_pdf(options: PrintOptions, pdf_path: &str) -> Result<i32> {
    #[cfg(target_os = "windows")]
    {
        return win::print_pdf(options, pdf_path);
    }

    #[cfg(target_os = "macos")]
    {
        return macos::print_pdf(options, pdf_path);
    }

    #[cfg(target_os = "linux")]
    {
        return linux::print_pdf(options, pdf_path);
    }

    #[allow(unreachable_code)]
    Err(PrinterError::Message("Unsupported platform".into()))
}

/// Sau khi gửi lệnh in: chờ vài giây xem hệ thống có liên lạc được với máy in không.
/// `false`: lệnh vẫn nằm trong hàng đợi, tự in khi máy in kết nối lại.
/// Windows báo máy in ngoại tuyến ngay trong `print_pdf` nên không cần chờ.
pub fn wait_until_connected(printer: Option<&str>) -> bool {
    #[cfg(target_os = "macos")]
    return macos::wait_until_connected(printer);

    #[cfg(not(target_os = "macos"))]
    {
        let _ = printer;
        true
    }
}
