//! Vẽ trang PDF thành ảnh xám bằng CoreGraphics có sẵn của macOS.

use crate::{PrinterError, Result, escpos::GrayPage};
use libc::{c_int, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGAffineTransform([f64; 6]);

const CROP_BOX: c_int = 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release: *const c_void,
    ) -> *mut c_void;
    fn CGPDFDocumentCreateWithProvider(provider: *mut c_void) -> *mut c_void;
    fn CGPDFDocumentGetPage(document: *mut c_void, number: usize) -> *mut c_void;
    fn CGPDFPageGetBoxRect(page: *mut c_void, kind: c_int) -> CGRect;
    fn CGPDFPageGetRotationAngle(page: *mut c_void) -> c_int;
    fn CGPDFPageGetDrawingTransform(
        page: *mut c_void,
        kind: c_int,
        rect: CGRect,
        rotate: c_int,
        keep_ratio: bool,
    ) -> CGAffineTransform;
    fn CGColorSpaceCreateDeviceGray() -> *mut c_void;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        row_bytes: usize,
        space: *mut c_void,
        info: u32,
    ) -> *mut c_void;
    fn CGContextScaleCTM(context: *mut c_void, x: f64, y: f64);
    fn CGContextConcatCTM(context: *mut c_void, transform: CGAffineTransform);
    fn CGContextDrawPDFPage(context: *mut c_void, page: *mut c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
}

/// Đối tượng CoreFoundation tự giải phóng.
struct Owned(*mut c_void);

impl Owned {
    fn new(object: *mut c_void) -> Result<Self> {
        if object.is_null() {
            return Err(PrinterError::Message("Không vẽ được trang PDF.".into()));
        }
        Ok(Self(object))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}

/// `pages`: chỉ số trang tính từ 0. Trang được co giãn cho vừa `width` điểm.
pub(crate) fn render_gray(pdf: &[u8], pages: &[usize], width: usize) -> Result<Vec<GrayPage>> {
    unsafe {
        // Không sao chép: `pdf` sống lâu hơn mọi đối tượng tạo trong hàm.
        let provider = Owned::new(CGDataProviderCreateWithData(
            std::ptr::null_mut(),
            pdf.as_ptr().cast(),
            pdf.len(),
            std::ptr::null(),
        ))?;
        let document = Owned::new(CGPDFDocumentCreateWithProvider(provider.0))?;
        let gray = Owned::new(CGColorSpaceCreateDeviceGray())?;

        pages
            .iter()
            .map(|&index| {
                // Trang do document giữ, không phải giải phóng.
                let page = CGPDFDocumentGetPage(document.0, index + 1);
                if page.is_null() {
                    return Err(PrinterError::Message("Không đọc được trang PDF.".into()));
                }
                let shown = CGPDFPageGetBoxRect(page, CROP_BOX);
                let (w, h) = if CGPDFPageGetRotationAngle(page).rem_euclid(180) == 90 {
                    (shown.height, shown.width)
                } else {
                    (shown.width, shown.height)
                };
                let scale = width as f64 / w;
                let height = (h * scale).ceil() as usize;
                let mut pixels = vec![255u8; width * height];
                let context = Owned::new(CGBitmapContextCreate(
                    pixels.as_mut_ptr().cast(),
                    width,
                    height,
                    8,
                    width,
                    gray.0,
                    0,
                ))?;
                CGContextScaleCTM(context.0, scale, scale);
                let area = CGRect { x: 0.0, y: 0.0, width: w, height: h };
                CGContextConcatCTM(
                    context.0,
                    CGPDFPageGetDrawingTransform(page, CROP_BOX, area, 0, true),
                );
                CGContextDrawPDFPage(context.0, page);
                drop(context);
                Ok(GrayPage { width, pixels })
            })
            .collect()
    }
}
