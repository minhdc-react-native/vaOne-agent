use crate::paper::{AUTO_PAPER, pdf_papers, split_by_paper};
use crate::{PrintOptions, PrinterError, PrinterInfo, PrinterStatus, Result};
use libc::{c_char, c_int, c_void};
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

#[repr(C)]
pub struct cups_option_t {
    pub name: *const c_char,
    pub value: *const c_char,
}

#[repr(C)]
pub struct cups_dest_t {
    pub name: *const c_char,
    pub instance: *const c_char,
    pub is_default: c_int,
    pub num_options: c_int,
    pub options: *mut cups_option_t,
}

#[link(name = "cups")]
unsafe extern "C" {
    fn cupsLastErrorString() -> *const c_char;

    fn cupsGetDests(dests: *mut *mut cups_dest_t) -> c_int;

    fn cupsFreeDests(num_dests: c_int, dests: *mut cups_dest_t);

    fn cupsGetOption(
        name: *const c_char,
        num_options: c_int,
        options: *const cups_option_t,
    ) -> *const c_char;

    fn cupsGetNamedDest(
        http: *mut c_void,
        name: *const c_char,
        instance: *const c_char,
    ) -> *mut cups_dest_t;

    fn cupsPrintFile(
        printer: *const c_char,
        filename: *const c_char,
        title: *const c_char,
        num_options: c_int,
        options: *const cups_option_t,
    ) -> c_int;
}

pub fn get_printers() -> Result<Vec<PrinterInfo>> {
    unsafe {
        let mut dests: *mut cups_dest_t = std::ptr::null_mut();

        let count = cupsGetDests(&mut dests);

        let mut printers = Vec::with_capacity(count as usize);

        for i in 0..count {
            let dest = &*dests.add(i as usize);

            let id = if dest.name.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(dest.name)
                    .to_string_lossy()
                    .into_owned()
            };

            let display_name = get_option(dest, "printer-info").unwrap_or_else(|| id.clone());

            printers.push(PrinterInfo {
                id,
                name: display_name,
                model: get_option(dest, "printer-make-and-model"),
                location: get_option(dest, "printer-location"),
                uri: get_option(dest, "device-uri"),
                is_default: dest.is_default != 0,
            });
        }

        cupsFreeDests(count, dests);

        Ok(printers)
    }
}

fn get_default_printer_id() -> Result<String> {
    get_printers()?
        .into_iter()
        .find(|p| p.is_default)
        .map(|p| p.id)
        .ok_or_else(|| PrinterError::Message("Default printer not found".into()))
}

fn get_option(dest: &cups_dest_t, key: &str) -> Option<String> {
    unsafe {
        for i in 0..dest.num_options {
            let option = &*dest.options.add(i as usize);

            if option.name.is_null() {
                continue;
            }

            let name = std::ffi::CStr::from_ptr(option.name).to_string_lossy();

            if name == key {
                if option.value.is_null() {
                    return None;
                }

                return Some(
                    std::ffi::CStr::from_ptr(option.value)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }

        None
    }
}

pub fn print_pdf(options: PrintOptions, pdf_path: &str) -> Result<i32> {
    println!("option={:#?}", options);
    let printer_name = match &options.printer {
        Some(printer) => printer.clone(),
        None => get_default_printer_id()?,
    };
    check_ready(&printer_name)?;

    if options.paper.as_deref() != Some(AUTO_PAPER) {
        return submit(&printer_name, options, pdf_path);
    }

    let pdf = std::fs::read(pdf_path).map_err(|e| PrinterError::Message(e.to_string()))?;
    let mut job_id = 0;
    for job in split_by_paper(&options, &pdf_papers(&pdf)?)? {
        job_id = submit(&printer_name, job, pdf_path)?;
    }
    Ok(job_id)
}

/// Gửi nguyên các byte lệnh tới máy in, không qua bộ xử lý của driver.
pub(crate) fn print_raw(printer: Option<&str>, data: &[u8]) -> Result<()> {
    let printer = match printer {
        Some(printer) => printer.to_owned(),
        None => get_default_printer_id()?,
    };
    check_ready(&printer)?;

    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!(
        "vaone-raw-{}-{}.bin",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::write(&file, data).map_err(|e| PrinterError::Message(e.to_string()))?;
    let result = send_file(
        &printer,
        vec![c"raw".to_owned()],
        vec![c"true".to_owned()],
        &file.to_string_lossy(),
    );
    // CUPS đã chép file vào hàng đợi.
    let _ = std::fs::remove_file(&file);
    result.map(|_| ())
}

/// Từ chối in khi máy in đang báo lỗi.
fn check_ready(printer_name: &str) -> Result<()> {
    let status = get_printer_status(printer_name)?;
    println!("status printer={:#?}", status);
    if status.has_error {
        return Err(PrinterError::Message(if !status.messages.is_empty() {
            status.messages.join(", ")
        } else if !status.accepting {
            "Máy in hiện không nhận lệnh in.".into()
        } else if status.state == 5 {
            "Máy in đang tạm dừng.".into()
        } else {
            "Máy in đang gặp lỗi.".into()
        }));
    }
    Ok(())
}

/// Đủ để CUPS khởi động lệnh in và báo trạng thái kết nối.
const CONNECT_MIN_WAIT: Duration = Duration::from_secs(2);
/// Máy in mạng đang ngủ có thể mất vài giây mới trả lời.
const CONNECT_MAX_WAIT: Duration = Duration::from_secs(8);

/// CUPS nhận lệnh in cả khi không thấy máy in, nên phải xem trạng thái sau khi gửi.
/// Không từ chối trước khi in: CUPS chỉ cập nhật trạng thái này khi có lệnh in chạy,
/// máy in đã bật lại vẫn có thể còn ghi là ngoại tuyến.
pub fn wait_until_connected(printer: Option<&str>) -> bool {
    let Some(printer) = printer
        .map(str::to_owned)
        .or_else(|| get_default_printer_id().ok())
    else {
        return true;
    };
    let start = Instant::now();
    std::thread::sleep(CONNECT_MIN_WAIT);
    loop {
        match get_printer_status(&printer) {
            Ok(status) if is_unreachable(&status.reasons) => {}
            // Không đọc được trạng thái thì không kết luận là mất kết nối
            _ => return true,
        }
        if start.elapsed() >= CONNECT_MAX_WAIT {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Khác `is_error_reason`: tính cả "offline-report", là cách macOS báo không tìm thấy máy in.
fn is_unreachable(reasons: &[String]) -> bool {
    reasons
        .iter()
        .any(|r| matches!(reason_base(r), "offline" | "connecting-to-device"))
}

/// Gửi một lệnh in tới CUPS.
fn submit(printer_name: &str, options: PrintOptions, pdf_path: &str) -> Result<i32> {
    // =========================
    // Build CUPS options
    // =========================

    let mut option_names: Vec<CString> = Vec::new();
    let mut option_values: Vec<CString> = Vec::new();

    // copies
    if let Some(copies) = options.copies {
        option_names.push(CString::new("copies").unwrap());

        option_values.push(CString::new(copies.to_string()).unwrap());
    }

    // duplex
    if let Some(duplex) = options.duplex {
        option_names.push(CString::new("sides").unwrap());

        option_values.push(
            CString::new(if duplex {
                "two-sided-long-edge"
            } else {
                "one-sided"
            })
            .unwrap(),
        );
    }

    // color
    if let Some(color) = options.color {
        option_names.push(CString::new("print-color-mode").unwrap());

        option_values.push(CString::new(if color { "color" } else { "monochrome" }).unwrap());
    }

    // paper
    if let Some(paper) = options.paper {
        option_names.push(CString::new("media").unwrap());

        // Dữ liệu từ request HTTP: chuỗi chứa NUL thì báo lỗi, không panic.
        option_values.push(
            CString::new(paper).map_err(|e| PrinterError::Message(e.to_string()))?,
        );
    }

    // landscape
    if let Some(landscape) = options.landscape {
        option_names.push(CString::new("orientation-requested").unwrap());

        option_values.push(
            CString::new(if landscape {
                "4" // landscape
            } else {
                "3" // portrait
            })
            .unwrap(),
        );
    }

    // page ranges
    if let Some(page_ranges) = options.page_ranges {
        option_names.push(CString::new("page-ranges").unwrap());

        option_values.push(
            CString::new(page_ranges).map_err(|e| PrinterError::Message(e.to_string()))?,
        );
    }

    send_file(printer_name, option_names, option_values, pdf_path)
}

/// Gửi một file tới CUPS kèm các tùy chọn (tên và giá trị theo cặp).
fn send_file(
    printer_name: &str,
    option_names: Vec<CString>,
    option_values: Vec<CString>,
    path: &str,
) -> Result<i32> {
    unsafe {
        let printer =
            CString::new(printer_name).map_err(|e| PrinterError::Message(e.to_string()))?;
        let file = CString::new(path).map_err(|e| PrinterError::Message(e.to_string()))?;
        let title = CString::new("Print Job").unwrap();

        // Convert sang cups_option_t
        let mut cups_options: Vec<cups_option_t> = Vec::new();

        for i in 0..option_names.len() {
            cups_options.push(cups_option_t {
                name: option_names[i].as_ptr(),
                value: option_values[i].as_ptr(),
            });
        }

        let job_id = cupsPrintFile(
            printer.as_ptr(),
            file.as_ptr(),
            title.as_ptr(),
            cups_options.len() as i32,
            cups_options.as_ptr(),
        );

        if job_id == 0 {
            let err = CStr::from_ptr(cupsLastErrorString())
                .to_string_lossy()
                .into_owned();

            return Err(PrinterError::Message(err));
        }

        Ok(job_id)
    }
}

pub fn get_printer_status(printer: &str) -> Result<PrinterStatus> {
    unsafe {
        let printer = CString::new(printer).map_err(|e| PrinterError::Message(e.to_string()))?;

        let dest_ptr = cupsGetNamedDest(std::ptr::null_mut(), printer.as_ptr(), std::ptr::null());

        if dest_ptr.is_null() {
            return Err(PrinterError::Message("Không tìm thấy máy in.".into()));
        }

        // cupsGetNamedDest cấp phát mới: phải giải phóng sau khi đọc xong
        // (trước đây bị rò rỉ mỗi lần in).
        struct DestGuard(*mut cups_dest_t);
        impl Drop for DestGuard {
            fn drop(&mut self) {
                unsafe { cupsFreeDests(1, self.0) };
            }
        }
        let _dest_guard = DestGuard(dest_ptr);

        let dest = &*dest_ptr;

        let get = |name: &str| -> Option<String> {
            let key = CString::new(name).unwrap();

            let value = cupsGetOption(key.as_ptr(), dest.num_options, dest.options);

            if value.is_null() {
                None
            } else {
                Some(CStr::from_ptr(value).to_string_lossy().into_owned())
            }
        };

        let state = get("printer-state")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);

        let reasons: Vec<String> = get("printer-state-reasons")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let accepting = get("printer-is-accepting-jobs")
            .map(|v| v == "true")
            .unwrap_or(true);

        let error_reasons: Vec<&str> = reasons
            .iter()
            .map(String::as_str)
            .filter(|reason| is_error_reason(reason))
            .collect();

        let has_error = !accepting || state == 5 || !error_reasons.is_empty();

        let messages: Vec<String> = error_reasons
            .iter()
            .map(|reason| translate_reason(reason).to_string())
            .collect();

        Ok(PrinterStatus {
            state,
            reasons,
            messages,
            accepting,
            has_error,
        })
    }
}

/// Bỏ hậu tố mức độ của CUPS: "-error" / "-warning" / "-report".
fn reason_base(reason: &str) -> &str {
    reason
        .strip_suffix("-error")
        .or_else(|| reason.strip_suffix("-warning"))
        .or_else(|| reason.strip_suffix("-report"))
        .unwrap_or(reason)
}

fn translate_reason(reason: &str) -> &'static str {
    match reason_base(reason) {
        "offline" | "offline-report" => "Máy in đang ngoại tuyến",

        "media-empty" | "media-empty-report" => "Máy in hết giấy",

        "media-jam" | "media-jam-report" => "Máy in bị kẹt giấy",

        "door-open" | "door-open-report" => "Nắp máy in đang mở",

        "paused" | "paused-report" => "Máy in đang tạm dừng",

        "toner-low" | "toner-low-report" => "Mực in sắp hết",

        "toner-empty"
        | "toner-empty-report"
        | "marker-supply-empty"
        | "marker-supply-empty-report" => "Máy in đã hết mực",

        "none" => "Máy in sẵn sàng",

        _ => "Không xác định",
    }
}

fn is_error_reason(reason: &str) -> bool {
    // CUPS: "-report" chỉ là thông tin; không hậu tố, "-error", "-warning"
    // mới là trạng thái lỗi. Trước đây coi "-report" là lỗi (từ chối in
    // nhầm) và bỏ sót "-error" (vd. media-jam-error, offline-error).
    if reason.ends_with("-report") {
        return false;
    }

    matches!(
        reason_base(reason),
        "offline"
            | "media-empty"
            | "media-jam"
            | "door-open"
            | "paused"
            | "toner-empty"
            | "marker-supply-empty"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_report_means_unreachable() {
        let reasons = |text: &str| text.split(',').map(String::from).collect::<Vec<_>>();
        // Trạng thái thật của máy HP khi không có trên mạng
        assert!(is_unreachable(&reasons(
            "toner-low-warning,offline-report,connecting-to-device"
        )));
        assert!(!is_unreachable(&reasons("toner-low-warning")));
        assert!(!is_unreachable(&reasons("none")));
    }

    /// Chỉ đọc trạng thái máy in mặc định, không in: cargo test -- --ignored --nocapture
    #[test]
    #[ignore = "phụ thuộc máy in của máy đang chạy"]
    fn default_printer_connection() {
        let printer = get_default_printer_id().unwrap();
        println!("reasons={:?}", get_printer_status(&printer).unwrap().reasons);
        println!("connected={}", wait_until_connected(None));
    }
}
