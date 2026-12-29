//! Versioned QR module data from Vashop. No image decode, font, HTTP or filesystem access.
use crate::{models::LRCElement, utils::Unit};
use base64::{engine::general_purpose::STANDARD, Engine};
use printpdf::{Color, Greyscale, LinePoint, Op, PaintMode, Point, Polygon, PolygonRing, WindingOrder};
use serde::Deserialize;

pub const MATRIX_PREFIX: &str = "data:application/vnd.vashop.qr-matrix+json;base64,";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Matrix {
    version: u8,
    rows: Vec<String>,
}

fn rect(x: f32, top: f32, width: f32, height: f32) -> PolygonRing {
    PolygonRing {
        points: [(x, top), (x + width, top), (x + width, top - height), (x, top - height)]
            .into_iter()
            .map(|(x, y)| LinePoint { p: Point::new(Unit::px_to_mm(x), Unit::px_to_mm(y)), bezier: false })
            .collect(),
    }
}

pub fn render_matrix(ops: &mut Vec<Op>, element: &LRCElement, page_height: f32, source: &str)
    -> Result<(), Box<dyn std::error::Error>>
{
    let encoded = source.strip_prefix(MATRIX_PREFIX).ok_or("Invalid QR matrix format")?;
    if encoded.len() > 64_000 { return Err("QR matrix is too large".into()); }
    let data: Matrix = serde_json::from_slice(&STANDARD.decode(encoded)?)?;
    let n = data.rows.len();
    if data.version != 1 || !(29..=185).contains(&n) || (n - 29) % 4 != 0 ||
        data.rows.iter().any(|row| row.len() != n || row.bytes().any(|b| b != b'0' && b != b'1')) {
        return Err("Invalid QR matrix dimensions or modules".into());
    }
    if !data.rows.iter().any(|row| row.contains('1')) { return Err("Empty QR matrix".into()); }
    for (y, row) in data.rows.iter().enumerate() {
        for (x, bit) in row.bytes().enumerate() {
            if (x < 4 || y < 4 || x >= n - 4 || y >= n - 4) && bit != b'0' {
                return Err("QR matrix is missing its quiet zone".into());
            }
        }
    }
    if ![element.x, element.y, element.width, element.height, page_height].iter().all(|v| v.is_finite()) ||
        element.width <= 0.0 || element.height <= 0.0 {
        return Err("Invalid QR placement".into());
    }

    let side = element.width.min(element.height);
    let x = element.x + (element.width - side) / 2.0;
    let top = page_height - element.y - (element.height - side) / 2.0;
    let cell = side / n as f32;
    let mut rings = Vec::new();
    // One filled path with horizontal runs keeps the PDF compact and sharp at any print resolution.
    for (y, row) in data.rows.iter().enumerate() {
        let bytes = row.as_bytes();
        let mut col = 0;
        while col < n {
            if bytes[col] == b'0' { col += 1; continue; }
            let start = col;
            while col < n && bytes[col] == b'1' { col += 1; }
            rings.push(rect(x + start as f32 * cell, top - y as f32 * cell, (col - start) as f32 * cell, cell));
        }
    }
    ops.push(Op::SaveGraphicsState);
    ops.push(Op::SetFillColor { col: Color::Greyscale(Greyscale::new(1.0, None)) });
    ops.push(Op::DrawPolygon { polygon: Polygon { rings: vec![rect(x, top, side, side)], mode: PaintMode::Fill, winding_order: WindingOrder::NonZero } });
    ops.push(Op::SetFillColor { col: Color::Greyscale(Greyscale::new(0.0, None)) });
    ops.push(Op::DrawPolygon { polygon: Polygon { rings, mode: PaintMode::Fill, winding_order: WindingOrder::NonZero } });
    ops.push(Op::RestoreGraphicsState);
    Ok(())
}
