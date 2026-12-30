use crate::utils::Unit;
use base64::{engine::general_purpose::STANDARD, Engine};
use printpdf::*;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::models::LRCElement;

const DEFAULT_DPI: f32 = 96.0;

/// Decode Base64 -> RawImage
fn load_raw_image(base64: &str) -> Result<RawImage, Box<dyn std::error::Error>> {
    if is_url(base64) {
        return Err(format!("chưa tải được ảnh {base64}").into());
    }
    let encoded = base64
        .split_once(',')
        .map(|(_, value)| value)
        .unwrap_or(base64);

    let bytes = STANDARD.decode(encoded)?;

    let mut warnings = Vec::new();

    Ok(RawImage::decode_from_bytes(&bytes, &mut warnings)?)
}

pub fn is_url(src: &str) -> bool {
    src.starts_with("http://") || src.starts_with("https://")
}

/// Ảnh đã nằm trong PDF: mã để vẽ và cỡ thật tính bằng px.
struct Embedded {
    id: XObjectId,
    width: f32,
    height: f32,
}

/// Nhúng ảnh vào PDF. Cùng một nguồn (link hoặc base64) chỉ nhúng một lần.
fn embed(doc: &mut PdfDocument, src: &str) -> Result<Embedded, Box<dyn std::error::Error>> {
    embed_as(doc, src, src)
}

fn embed_as(doc: &mut PdfDocument, key: &str, base64: &str) -> Result<Embedded, Box<dyn std::error::Error>> {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let id = XObjectId(format!("img{:016x}{:x}", hasher.finish(), key.len()));
    if let Some(XObject::Image(image)) = doc.resources.xobjects.map.get(&id) {
        return Ok(Embedded { width: image.width as f32, height: image.height as f32, id });
    }
    let image = load_raw_image(base64)?;
    let (width, height) = (image.width as f32, image.height as f32);
    doc.resources.xobjects.map.insert(id.clone(), XObject::Image(image));
    Ok(Embedded { id, width, height })
}

/// Nhúng sẵn ảnh đã tải về từ link; lúc vẽ chỉ cần link là tìm lại được.
pub fn embed_url(doc: &mut PdfDocument, url: &str, base64: &str) -> Result<(), Box<dyn std::error::Error>> {
    embed_as(doc, url, base64).map(|_| ())
}

/// Hàm dùng chung để vẽ ảnh
fn draw_image(
    ops: &mut Vec<Op>,
    image: Embedded,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    page_height: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    let img_width_mm = Unit::px_to_mm(image.width);
    let img_height_mm = Unit::px_to_mm(image.height);

    let target_width_mm = Unit::px_to_mm(width);
    let target_height_mm = Unit::px_to_mm(height);

    let scale_x = target_width_mm / img_width_mm;
    let scale_y = target_height_mm / img_height_mm;

    // Hệ tọa độ PDF: gốc dưới bên trái
    let pdf_y = page_height - y - height;

    ops.push(Op::UseXobject {
        id: image.id,
        transform: XObjectTransform {
            translate_x: Some(Unit::px_to_mm(x).into_pt()),
            translate_y: Some(Unit::px_to_mm(pdf_y).into_pt()),
            rotate: None,
            scale_x: Some(scale_x),
            scale_y: Some(scale_y),
            dpi: Some(DEFAULT_DPI),
        },
    });

    Ok(())
}

/// Render background
pub fn render_background_image(
    doc: &mut PdfDocument,
    ops: &mut Vec<Op>,
    src: Option<String>,
    page_width: f32,
    page_height: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(src) = src else {
        return Ok(());
    };

    let src = src.trim();

    if src.is_empty() {
        return Ok(());
    }

    let image = match embed(doc, src) {
        Ok(img) => img,
        Err(e) => {
            println!("Load background image error: {e}");
            return Ok(());
        }
    };

    // Background chỉ còn 20% độ đậm
    let gs = ExtendedGraphicsState::default()
        .with_current_fill_alpha(0.2)
        .with_current_stroke_alpha(0.2);

    ops.push(Op::SaveGraphicsState);

    ops.push(Op::LoadGraphicsState {
        gs: doc.add_graphics_state(gs),
    });

    let _ = draw_image(
        ops,
        image,
        0.0,
        0.0,
        page_width,
        page_height,
        page_height,
    );

    ops.push(Op::RestoreGraphicsState);

    Ok(())
}

/// Render image element
pub fn render_image(
    doc: &mut PdfDocument,
    ops: &mut Vec<Op>,
    element: &LRCElement,
    page_height: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(src) = &element.content else {
        return Ok(());
    };

    let src = src.trim();

    if src.is_empty() {
        return Ok(());
    }

    if src.starts_with(crate::qr::MATRIX_PREFIX) {
        return crate::qr::render_matrix(ops, element, page_height, src);
    }

    let image = match embed(doc, src) {
        Ok(img) => img,
        Err(e) => {
            println!("Load image error: {e}");
            return Ok(());
        }
    };

    draw_image(
        ops,
        image,
        element.x,
        element.y,
        element.width,
        element.height,
        page_height,
    )
}

/// Ảnh trong ô của bảng: giữ tỉ lệ, đặt giữa khung.
pub fn render_image_fit(
    doc: &mut PdfDocument,
    ops: &mut Vec<Op>,
    element: &LRCElement,
    page_height: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    let src = element.content.as_deref().unwrap_or("").trim();
    if src.starts_with(crate::qr::MATRIX_PREFIX) {
        return render_image(doc, ops, element, page_height);
    }
    let image = embed(doc, src)?;
    let (w, h) = (image.width, image.height);
    if w <= 0.0 || h <= 0.0 || element.width <= 0.0 {
        return Ok(());
    }
    let scale = (element.width / w).min(element.height / h);
    let (w, h) = (w * scale, h * scale);
    let (x, y) = (element.x + (element.width - w) / 2.0, element.y + (element.height - h) / 2.0);
    draw_image(ops, image, x, y, w, h, page_height)
}
