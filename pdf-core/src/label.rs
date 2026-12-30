//! Khổ tem nhãn: trang in đúng bằng khổ tem, mỗi mặt hàng một tem, nhiều tem một hàng.
//! Bản TypeScript tương ứng: `pdf/label.ts`, dùng chung `tests/fixtures/label.cases.json`.

use printpdf::{CurTransMat, Mm, Op, PdfPage, Pt};
use serde::Deserialize;
use serde_json::Value;

use crate::utils::Unit;

/// Khoảng cách tính bằng px.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct LabelConfig {
    /// Số tem trên một hàng của cuộn.
    #[serde(default)]
    pub columns: Option<f32>,
    /// Khoảng cách ngang giữa hai tem.
    #[serde(default, rename = "gapX")]
    pub gap_x: Option<f32>,
    /// Phần đế thừa ở mỗi mép cuộn.
    #[serde(default)]
    pub edge: Option<f32>,
    /// Danh sách mà mỗi dòng in một tem. Không có: mỗi bản ghi một tem.
    #[serde(default)]
    pub source: Option<String>,
    /// Trường chứa số tem cần in.
    #[serde(default)]
    pub quantity: Option<String>,
}

fn get<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(root, |v, key| v.as_object()?.get(key))
}

/// Không có hoặc không phải số thì 1, bỏ phần lẻ, số âm là không in.
fn copies(data: &Value, field: Option<&str>) -> usize {
    let Some(field) = field.map(str::trim).filter(|f| !f.is_empty()) else {
        return 1;
    };
    let number = match get(data, field) {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => {
            let s = s.trim();
            let digits = s.trim_start_matches(['+', '-']);
            let plain = digits.starts_with(|c: char| c.is_ascii_digit())
                && digits.ends_with(|c: char| c.is_ascii_digit())
                && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.');
            if plain { s.parse::<f64>().ok() } else { None }
        }
        _ => None,
    };
    number.filter(|n| n.is_finite()).map_or(1, |n| n.floor().max(0.0) as usize)
}

/// Dữ liệu và số bản của từng tem. Trường của dòng được đưa ra ngoài cùng, đè lên trường
/// trùng tên của phiếu.
pub fn records(label: &LabelConfig, record: Value) -> Vec<(Value, usize)> {
    let source = label.source.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let rows = source.and_then(|s| get(&record, s)).and_then(Value::as_array);
    let datas = match rows {
        Some(rows) => rows
            .iter()
            .map(|row| {
                let mut data = record.clone();
                if let (Some(out), Some(row)) = (data.as_object_mut(), row.as_object()) {
                    out.extend(row.clone());
                }
                data
            })
            .collect(),
        None => vec![record],
    };
    datas
        .into_iter()
        .map(|data| {
            let n = copies(&data, label.quantity.as_deref());
            (data, n)
        })
        .collect()
}

/// Cách xếp tem trên một hàng, px.
pub struct Sheet {
    pub columns: usize,
    pub width: f32,
    edge: f32,
    step: f32,
}

pub fn sheet(label: &LabelConfig, width: f32) -> Sheet {
    let size = |v: Option<f32>| v.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0);
    let columns = size(label.columns).floor().clamp(1.0, 20.0);
    let (gap, edge) = (size(label.gap_x), size(label.edge));
    Sheet {
        columns: columns as usize,
        width: 2.0 * edge + columns * width + (columns - 1.0) * gap,
        edge,
        step: width + gap,
    }
}

/// Ghép các tem liên tiếp thành từng hàng của cuộn.
pub fn impose(labels: Vec<PdfPage>, sheet: &Sheet, height: Mm) -> Vec<PdfPage> {
    if sheet.columns == 1 && sheet.edge == 0.0 {
        return labels;
    }
    labels
        .chunks(sheet.columns)
        .map(|row| {
            let mut ops = Vec::new();
            for (i, page) in row.iter().enumerate() {
                let x = Unit::px_to_mm(sheet.edge + i as f32 * sheet.step).into_pt();
                ops.push(Op::SaveGraphicsState);
                ops.push(Op::SetTransformationMatrix { matrix: CurTransMat::Translate(x, Pt(0.0)) });
                ops.extend(page.ops.iter().cloned());
                ops.push(Op::RestoreGraphicsState);
            }
            PdfPage::new(Unit::px_to_mm(sheet.width), height, ops)
        })
        .collect()
}
