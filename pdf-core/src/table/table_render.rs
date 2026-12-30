use printpdf::{Op, PdfDocument};

use crate::{
    barcode::{self, Barcode},
    fonts::PdfFonts,
    image::render_image_fit,
    layout::TextLayout,
    models::{ElementStyle, LRCElement, TextElement, TextLayoutResult},
    table::{
        models::{CellMedia, TableCellLayout, TableLayoutResult, TableRowLayout},
        rect::Rect,
        table_border::TableBorder,
    },
    template::models::FormatterContext,
    text,
};
pub struct TableRenderer;

impl TableRenderer {
    pub fn draw(
        doc: &mut PdfDocument,
        ops: &mut Vec<Op>,
        layout: &TableLayoutResult,
        fonts: &PdfFonts,
        page_height: f32,
        style: &ElementStyle,
        ctx: FormatterContext,
    ) {
        let cells = || layout.headers.iter().chain(&layout.rows).flat_map(|r| &r.cells);
        // Có viền riêng: nền phủ kín ô trước, viền vẽ đè lên sau.
        if style.borders.is_some() || cells().any(|c| c.style.borders.is_some()) {
            for cell in cells() {
                Self::draw_background(ops, cell, fonts, 0.0, page_height);
            }
            TableBorder::draw_edges(ops, fonts, layout, style, page_height);
            for cell in cells() {
                Self::draw_content(doc, ops, cell, fonts, page_height, ctx.clone());
            }
            return;
        }

        TableBorder::draw(ops, fonts, layout, style, page_height);

        let border_width = style.border_width.unwrap_or(0.0);
        // header
        for row in &layout.headers {
            Self::draw_row(doc, ops, row, fonts, border_width, page_height, ctx.clone());
        }
        //body
        for row in &layout.rows {
            Self::draw_row(doc, ops, row, fonts, border_width, page_height, ctx.clone());
        }
    }
    fn draw_row(
        doc: &mut PdfDocument,
        ops: &mut Vec<Op>,
        row: &TableRowLayout,
        fonts: &PdfFonts,
        border_width: f32,
        page_height: f32,
        ctx: FormatterContext,
    ) {
        for cell in &row.cells {
            Self::draw_cell(doc, ops, cell, fonts, border_width, page_height, ctx.clone());
        }
    }
    fn draw_cell(
        doc: &mut PdfDocument,
        ops: &mut Vec<Op>,
        cell: &TableCellLayout,
        fonts: &PdfFonts,
        border_width: f32,
        page_height: f32,
        ctx: FormatterContext,
    ) {
        //--------------------------------------------------
        // Background
        //--------------------------------------------------

        Self::draw_background(ops, cell, fonts, border_width, page_height);
        Self::draw_content(doc, ops, cell, fonts, page_height, ctx);
    }

    fn draw_content(
        doc: &mut PdfDocument,
        ops: &mut Vec<Op>,
        cell: &TableCellLayout,
        fonts: &PdfFonts,
        page_height: f32,
        ctx: FormatterContext,
    ) {
        if let Some(media) = &cell.media {
            Self::draw_media(doc, ops, cell, media, fonts, page_height);
            return;
        }

        //--------------------------------------------------
        // Text
        //--------------------------------------------------

        let text = TextElement {
            name: None,
            x: cell.x + 2.0,
            y: cell.y + if cell.is_row { 2.0 } else { 0.0 },
            width: cell.width - 4.0,
            // Dòng dữ liệu cao = khối chữ cao nhất + 3px đệm: bỏ phần đệm để chữ
            // một dòng nằm ngang nhau dù mỗi ô căn dọc một kiểu.
            height: cell.height - if cell.is_row { 3.0 } else { 0.0 },
            content: cell.content.clone(),
            field_name: None,
            style: Some(cell.style.clone()),
            auto_height: Some(false),
            visible_if: None,
        };
        // if (text.x == 224.83746 && text.y == 287.9776) {
        //     println!("text style={:#?}", cell.style);
        // }
        let context = serde_json::json!({});
        let mut layout: TextLayoutResult =
            TextLayout::layout(&fonts, page_height, &text, &context, ctx);
        if cell.is_row && !cell.auto_height {
            TextLayout::clip_to_height(fonts, &text, &mut layout);
        }
        if let Some((from, count)) = cell.lines {
            layout.lines = layout.lines.into_iter().skip(from).take(count).collect();
        }
        text::draw_text(ops, &fonts, &text, &layout, page_height);
    }

    fn draw_media(
        doc: &mut PdfDocument,
        ops: &mut Vec<Op>,
        cell: &TableCellLayout,
        media: &CellMedia,
        fonts: &PdfFonts,
        page_height: f32,
    ) {
        if cell.content.is_empty() {
            return;
        }
        const PAD: f32 = CellMedia::PAD;
        let room = (cell.width - 2.0 * PAD).max(0.0);
        let width = media.width.unwrap_or(room).min(room);
        let left = match cell.style.text_align.as_deref() {
            Some("center") => (room - width) / 2.0,
            Some("right") => room - width,
            _ => 0.0,
        };
        let free = cell.height - 2.0 * PAD - media.height;
        let top = match cell.style.vertical_align.as_deref() {
            Some("middle") => free / 2.0,
            Some("bottom") => free,
            _ => 0.0,
        };
        let element = LRCElement {
            name: None,
            x: cell.x + PAD + left,
            y: cell.y + PAD + top,
            field_name: None,
            content: Some(cell.content.clone()),
            width,
            height: media.height,
            visible_if: None,
            // Nền của ô đã tô rồi.
            style: Some(ElementStyle { background_color: None, ..cell.style.clone() }),
            visible: None,
            barcode: None,
        };
        if media.kind == "image" {
            let _ = render_image_fit(doc, ops, &element, page_height);
        } else {
            let code = Barcode { kind: media.kind.clone(), value: String::new(), show_text: media.show_text };
            barcode::draw(ops, fonts, &element, &code, page_height);
        }
    }

    fn draw_background(
        ops: &mut Vec<Op>,
        cell: &TableCellLayout,
        fonts: &PdfFonts,
        border_width: f32,
        page_height: f32,
    ) {
        const DEFAULT_HEADER_BACKGROUND: &str = "#fafafa";

        let color = if cell.is_row {
            // Row bình thường: chỉ tô nếu có màu và không phải transparent
            match cell.style.background_color.as_deref() {
                Some(c) if !c.eq_ignore_ascii_case("transparent") => Some(c),
                _ => None,
            }
        } else {
            // Header: mặc định #fafafa nếu không có màu
            Some(match cell.style.background_color.as_deref() {
                Some(c) if !c.eq_ignore_ascii_case("transparent") => c,
                _ => DEFAULT_HEADER_BACKGROUND,
            })
        };
        if let Some(color) = color {
            Rect::fill(
                ops,
                fonts,
                cell.x + border_width,
                page_height - cell.y - cell.height + border_width,
                cell.width - border_width * 2.0,
                cell.height - border_width * 2.0,
                color,
            );
        }
    }
}
