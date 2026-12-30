use crate::binder::DynamicContent;
use crate::fonts::PdfFonts;
use crate::image;
use crate::label::{self, LabelConfig};
use crate::pagination::page::{PageLayout, PreparedReport};
use crate::utils::{get_formatter_context, Unit};
use crate::{layout::TextLayout, models::*, utils::load_fonts};
use printpdf::{PdfDocument, PdfPage, PdfSaveOptions, Pt};
use serde_json::{json, Value};

use std::collections::{BTreeSet, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::ElementVecExt;
use crate::pagination::{
    layout_builder::LayoutBuilder,
    paginator::{PageItem, Paginator},
    PageRenderer,
};
use crate::table::table_row::TableRow;

/// Render không tải ảnh từ mạng: ảnh là link thì chỗ đó để trống.
pub fn render_bytes<F>(
    docs: Vec<PdfTemplate>,
    datas: Vec<serde_json::Value>,
    progress: &mut F,
) -> anyhow::Result<Vec<u8>>
where
    F: FnMut(serde_json::Value),
{
    render_bytes_with(docs, datas, |_| HashMap::new(), progress)
}

/// `fetch` nhận các link ảnh có trong bản in (mỗi link một lần) và trả về ảnh base64
/// theo link. pdf-core không tự gọi mạng. Link không có trong kết quả thì để trống.
pub fn render_bytes_with<F, I>(
    docs: Vec<PdfTemplate>,
    datas: Vec<serde_json::Value>,
    fetch: I,
    progress: &mut F,
) -> anyhow::Result<Vec<u8>>
where
    F: FnMut(serde_json::Value),
    I: FnOnce(Vec<String>) -> HashMap<String, String>,
{
    anyhow::ensure!(!docs.is_empty(), "docs is empty");

    let mut pdf = PdfDocument::new("Report");
    let fonts = load_fonts(&mut pdf)?;

    let mut prepared = Vec::new();
    // Tem nhãn: cấu hình, bề rộng một tem, số bản. Báo cáo thường là None.
    let mut jobs = Vec::new();
    let mut labels = 0usize;
    let has_label = docs.iter().any(|d| d.label.is_some());

    for (i, data) in datas.into_iter().enumerate() {
        let doc = docs.get(i).cloned().unwrap_or_else(|| docs[0].clone());

        let Some(config) = doc.label.clone() else {
            prepared.push(prepare_report(doc, data, &fonts)?);
            jobs.push(None);
            continue;
        };
        for (data, copies) in label::records(&config, data) {
            labels += copies;
            anyhow::ensure!(labels <= MAX_LABELS, "Số tem cần in vượt quá {MAX_LABELS}, hãy kiểm tra trường số lượng.");
            if copies > 0 {
                prepared.push(prepare_report(doc.clone(), data, &fonts)?);
                jobs.push(Some((config.clone(), doc.width, copies)));
            }
        }
    }
    anyhow::ensure!(!prepared.is_empty() || !has_label, "Không có tem nào cần in.");

    let urls = image_urls(&prepared);
    if !urls.is_empty() {
        for (url, base64) in fetch(urls) {
            if let Err(e) = image::embed_url(&mut pdf, &url, &base64) {
                eprintln!("[pdf-core] Bỏ qua ảnh {url}: {e}");
            }
        }
    }

    // Tính tổng số trang
    let total_pages: usize = prepared.iter().map(|r| r.pages.len()).sum();

    // Render
    let mut start_page = 1;
    let total = prepared.len();

    // Page number
    let mut start_page_number = 1;
    let mut total_pages_number = total_pages;

    // Các hàng tem đang chờ ghép; tem của nhiều bản ghi nối tiếp nhau trên cùng một hàng.
    let mut waiting: Option<LabelRun> = None;

    for (index, (report, job)) in prepared.into_iter().zip(jobs).enumerate() {
        let first_page = pdf.pages.len();
        let continuous_page_numbering = report.ctx.continuous_page_numbering;

        if !continuous_page_numbering {
            total_pages_number = report.pages.len();
        }

        progress(json!({
            "currentReport": index + 1,
            "totalReport": total,
        }));

        start_page = render_single(
            &mut pdf,
            &fonts,
            report,
            start_page,
            total_pages,
            start_page_number,
            total_pages_number,
            progress,
        )?;

        start_page_number = start_page;

        if !continuous_page_numbering {
            start_page_number = 1;
        }

        let Some((config, width, copies)) = job else {
            // Báo cáo thường xen giữa: ghép xong phần tem trước đó rồi mới tới nó.
            let own = pdf.pages.split_off(first_page);
            flush_labels(&mut pdf, &mut waiting);
            pdf.pages.extend(own);
            continue;
        };
        let own = pdf.pages.split_off(first_page);
        let height = own.first().map(|p| p.media_box.height);
        if !matches!(&waiting, Some(run) if run.config == config && run.width == width && Some(run.height) == height) {
            flush_labels(&mut pdf, &mut waiting);
        }
        let Some(height) = height else { continue };
        // Cùng một tem thì dùng lại nội dung đã vẽ, ảnh không bị nhúng lặp lại.
        waiting
            .get_or_insert_with(|| LabelRun { config, width, height, pages: Vec::new() })
            .pages
            .extend((0..copies).flat_map(|_| own.iter().cloned()));
    }
    flush_labels(&mut pdf, &mut waiting);

    progress(json!({
        "message": "Đang lưu file pdf...",
        "current": 0
    }));

    // Lưu PDF trực tiếp vào bytes
    let mut warnings = Vec::new();

    let bytes = pdf.save(&PdfSaveOptions::default(), &mut warnings);

    Ok(compress_page_streams(bytes))
}

/// Link ảnh trong các trang đã dàn: ảnh rời, ảnh trong Grid và cột ảnh của bảng.
fn image_urls(reports: &[PreparedReport]) -> Vec<String> {
    let mut urls = BTreeSet::new();
    let mut add = |src: &str| {
        let src = src.trim();
        if image::is_url(src) {
            urls.insert(src.to_string());
        }
    };
    for report in reports {
        add(report.background_image.as_deref().unwrap_or(""));
        for item in report.pages.iter().flat_map(|p| &p.items) {
            match item {
                PageItem::Image { layout, .. } if layout.barcode.is_none() => add(layout.content.as_deref().unwrap_or("")),
                PageItem::Table { layout, .. } => layout
                    .headers
                    .iter()
                    .chain(&layout.rows)
                    .flat_map(|r| &r.cells)
                    .filter(|c| c.media.as_ref().is_some_and(|m| m.kind == "image"))
                    .for_each(|c| add(&c.content)),
                _ => {}
            }
        }
    }
    urls.into_iter().collect()
}

/// Số tem tối đa của một lần in, để số lượng nhập nhầm không làm treo máy.
const MAX_LABELS: usize = 20_000;

struct LabelRun {
    config: LabelConfig,
    width: f32,
    height: Pt,
    pages: Vec<PdfPage>,
}

fn flush_labels(pdf: &mut PdfDocument, waiting: &mut Option<LabelRun>) {
    if let Some(run) = waiting.take() {
        let sheet = label::sheet(&run.config, run.width);
        pdf.pages.extend(label::impose(run.pages, &sheet, run.height.into()));
    }
}

pub fn render_page<F>(
    docs: Vec<PdfTemplate>,
    datas: Vec<serde_json::Value>,
    output: &str,
    progress: &mut F,
) -> anyhow::Result<()>
where
    F: FnMut(serde_json::Value),
{
    render_page_with(docs, datas, output, |_| HashMap::new(), progress)
}

/// Như `render_bytes_with`, ghi ra file.
pub fn render_page_with<F, I>(
    docs: Vec<PdfTemplate>,
    datas: Vec<serde_json::Value>,
    output: &str,
    fetch: I,
    progress: &mut F,
) -> anyhow::Result<()>
where
    F: FnMut(serde_json::Value),
    I: FnOnce(Vec<String>) -> HashMap<String, String>,
{
    // Trước đây là bản sao gần như y hệt render_bytes: dùng chung để hai
    // đường render không bị lệch nhau khi sửa.
    let bytes = render_bytes_with(docs, datas, fetch, progress)?;
    std::fs::write(output, bytes)?;

    Ok(())
}

/// Nén (FlateDecode) content stream của các trang.
///
/// printpdf 0.8.2 bỏ qua `optimize` (lệnh compress bị comment trong thư viện)
/// nên mỗi trang là text thô ~45KB. Chỉ nén content stream của trang (không
/// đụng font/ảnh). Lỗi ở bất kỳ bước nào thì trả lại bytes gốc.
fn compress_page_streams(bytes: Vec<u8>) -> Vec<u8> {
    use flate2::{write::ZlibEncoder, Compression};
    use lopdf::{Document, Object};
    use std::io::Write;

    let mut doc = match Document::load_mem(&bytes) {
        Ok(doc) => doc,
        Err(e) => {
            eprintln!("[pdf-core] Bỏ qua nén PDF (load lỗi): {e}");
            return bytes;
        }
    };

    let content_ids: Vec<_> = doc
        .get_pages()
        .values()
        .flat_map(|page_id| doc.get_page_contents(*page_id))
        .collect();

    for id in content_ids {
        let Ok(Object::Stream(stream)) = doc.get_object_mut(id) else {
            continue;
        };
        // Đã có filter (đã nén) thì bỏ qua.
        if stream.dict.get(b"Filter").is_ok() {
            continue;
        }
        // Mức nén mặc định: Stream::compress() của lopdf dùng mức "best",
        // chậm gần gấp đôi tổng thời gian render mà file chỉ nhỏ hơn chút ít.
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        let compressed = match encoder
            .write_all(&stream.content)
            .and_then(|_| encoder.finish())
        {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[pdf-core] Bỏ qua nén PDF (compress lỗi): {e}");
                return bytes;
            }
        };
        if compressed.len() < stream.content.len() {
            stream.dict.set("Filter", "FlateDecode");
            stream.set_content(compressed);
        }
    }

    let mut out = Vec::with_capacity(bytes.len() / 4);
    match doc.save_to(&mut out) {
        Ok(_) => out,
        Err(e) => {
            eprintln!("[pdf-core] Bỏ qua nén PDF (save lỗi): {e}");
            bytes
        }
    }
}

fn render_single<F>(
    pdf: &mut PdfDocument,
    fonts: &PdfFonts,
    mut report: PreparedReport,
    start_page: usize,
    total_pages: usize,
    start_page_number: usize,
    total_pages_number: usize,
    progress: &mut F,
) -> anyhow::Result<usize>
where
    F: FnMut(serde_json::Value),
{
    let page_count = report.pages.len();

    bind_total_pages(&mut report, fonts, start_page_number, total_pages_number);

    if let Some(element) = &report.page_number {
        for (index, page) in report.pages.iter_mut().enumerate() {
            let context = json!({
                "page": start_page_number + index,
                "total": total_pages_number,
            });
            page.items.push(PageItem::Text {
                element: element.clone(),
                layout: TextLayout::layout(
                    fonts,
                    report.height,
                    element,
                    &context,
                    report.ctx.clone(),
                ),
            });
        }
    }

    PageRenderer::render(
        pdf,
        fonts,
        report.pages,
        report.width,
        report.height,
        report.ctx,
        report.background_image,
        start_page,
        total_pages,
        progress,
    )?;

    Ok(start_page + page_count)
}

fn bind_total_pages(
    report: &mut PreparedReport,
    fonts: &PdfFonts,
    start_page: usize,
    total_pages: usize,
) {
    let page_height = report.height;
    let formatter_context = report.ctx.clone();

    for (index, page) in report.pages.iter_mut().enumerate() {
        let current_page = start_page + index;
        let context = build_system_context(current_page, total_pages);
        for item in &mut page.items {
            let PageItem::Text { element, layout } = item else {
                continue;
            };

            let name = element.name.as_deref();

            let is_total_pages = name == Some("totalPages");
            let is_page_info = name.is_some_and(|name| name.starts_with("pageInfo"));

            if !is_total_pages && !is_page_info {
                continue;
            }

            // let mut watch = Vec::new();

            // if let Ok(dynamic) = serde_json::from_str::<DynamicContent>(&element.content) {
            //     watch = dynamic.watch;
            //     element.content = dynamic.fn_text;
            // }

            // context = TextLayout::build_context(&context, "", "value", &watch);

            let y = layout.y;
            let visible = layout.visible;
            let mut updated = TextLayout::layout(
                fonts,
                page_height,
                element,
                &context,
                formatter_context.clone(),
            );
            updated.y = y;
            updated.visible = visible;
            *layout = updated;
        }
    }
}

fn is_continuous_page(width_px: f32, height_px: f32) -> bool {
    let width = Unit::px_to_mm(width_px).0;
    let height = Unit::px_to_mm(height_px).0;

    const EPSILON: f32 = 2.0;

    const PAPER_SIZES: &[(f32, f32)] = &[
        (420.0, 594.0), // A2
        (297.0, 420.0), // A3
        (210.0, 297.0), // A4
        (148.0, 210.0), // A5
        (105.0, 148.0), // A6
        (216.0, 279.0), // Letter
        (216.0, 356.0), // Legal
    ];

    !PAPER_SIZES.iter().any(|&(w, h)| {
        ((width - w).abs() <= EPSILON && (height - h).abs() <= EPSILON)
            || ((width - h).abs() <= EPSILON && (height - w).abs() <= EPSILON)
    })
}

fn prepare_report(
    mut doc: PdfTemplate,
    data: Value,
    fonts: &PdfFonts,
) -> anyhow::Result<PreparedReport> {
    let (page_number, elements) = std::mem::take(&mut doc.elements).extract_page_number();

    doc.elements = elements;
    doc.elements.sort_by_y();

    let ctx = get_formatter_context(&data);

    let mut items = LayoutBuilder::build_items(&doc, fonts, &data, ctx.clone())?;

    // Tem cũng in liền một trang, nhưng giữ đúng cỡ chứ không cắt theo nội dung.
    let is_label = doc.label.is_some();
    let continuous = is_label || is_continuous_page(doc.width, doc.height);
    let margins = doc.flow_margins();

    if !continuous {
        for item in &mut items {
            if item.fix_position() {
                continue;
            }
            if let PageItem::Table { layout, .. } = item {
                let room = doc.height - margins.top - margins.bottom;
                let max = room - layout.header_height();
                let rows = std::mem::take(&mut layout.rows);
                layout.rows = TableRow::split_tall_rows(fonts, doc.height, rows, max, &ctx);
            }
        }
    }

    let (mut pages, mut height) = Paginator::paginate(items, doc.width, doc.height, continuous, margins)?;
    if is_label {
        height = doc.height;
        if pages.is_empty() {
            // Tem không có nội dung vẫn chiếm một tem trên cuộn.
            pages.push(PageLayout::new(0));
        }
    }

    Ok(PreparedReport {
        pages,
        ctx: ctx,
        page_number: if continuous {
            None
        } else {
            page_number.and_then(|p| p.as_text().cloned())
        },
        width: doc.width,
        height,
        background_image: doc.background_image,
    })
}

fn build_system_context(current_page: usize, total_pages: usize) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // Việt Nam = UTC+7
    let timestamp = now + 7 * 60 * 60;

    let seconds = timestamp % 60;
    let minutes = (timestamp / 60) % 60;
    let hours = (timestamp / 3600) % 24;

    // Tính ngày theo Unix timestamp
    let days = timestamp / 86400;

    // Thuật toán chuyển số ngày Unix thành ngày/tháng/năm
    let z = days as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    json!({
        "value": format!("{:02}", total_pages),
        "currentPage":format!("{:02}", current_page),
        "totalPages":format!("{:02}", total_pages),
        "date": format!("{:02}/{:02}/{:04}", d, m, year),
        "time": format!("{:02}:{:02}:{:02}", hours, minutes, seconds),
        "dateTime": format!(
            "{:02}/{:02}/{:04} {:02}:{:02}:{:02}",
            d, m, year,
            hours, minutes, seconds
        ),

        "year": format!("{:04}", year),
        "month": format!("{:02}", m),
        "day": format!("{:02}", d),
    })
}
