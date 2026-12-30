use crate::pagination::page::PageLayout;
use crate::pagination::paginator::PageItem;
use crate::utils::draw_watermark;
use crate::{
    barcode,
    fonts::PdfFonts,
    image::{render_background_image, render_image},
    table::table_render::TableRenderer,
    template::models::FormatterContext,
    text,
    utils::{draw_circle, draw_element_border, draw_line, Unit},
};

use printpdf::{Op, PdfDocument, PdfPage};
use serde_json::json;

pub struct PageRenderer;

impl PageRenderer {
    pub fn render<F>(
        doc: &mut PdfDocument,
        fonts: &PdfFonts,
        pages: Vec<PageLayout>,
        page_width: f32,
        page_height: f32,
        ctx: FormatterContext,
        background_image: Option<String>,
        start_page: usize,
        total_pages: usize,
        progress: &mut F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(serde_json::Value),
    {
        // let mut pdf_pages = Vec::new();
        for (index, page) in pages.into_iter().enumerate() {
            let mut ops = Vec::<Op>::new();
            let _ = render_background_image(
                doc,
                &mut ops,
                background_image.clone(),
                page_width,
                page_height,
            );
            if let Some(text) = ctx.text_demo.as_deref() {
                // println!(
                //     "text_demo={},width={},height={}",
                //     text, page_width, page_height
                // );
                let _ = draw_watermark(&mut ops, fonts, page_width, page_height, text);
            }
            for item in page.items {
                match item {
                    PageItem::Text { element, layout } => {
                        if let Some(style) = &element.style {
                            draw_element_border(
                                &mut ops,
                                fonts,
                                element.x,
                                page_height - element.y,
                                element.width,
                                element.height,
                                style,
                            );
                        }
                        text::draw_text(&mut ops, fonts, &element, &layout, page_height);
                    }

                    PageItem::Table { element, layout } => {
                        if let Some(style) = &element.style {
                            TableRenderer::draw(
                                doc,
                                &mut ops,
                                &layout,
                                fonts,
                                page_height,
                                style,
                                ctx.clone(),
                            );
                        }
                    }

                    PageItem::Line { element, layout } => {
                        if let Some(style) = &element.style {
                            draw_line(
                                &mut ops,
                                fonts,
                                layout.x,
                                page_height - layout.y,
                                layout.width,
                                layout.height,
                                style,
                            );
                        }
                    }

                    PageItem::Rect { element, layout } => {
                        if let Some(style) = &element.style {
                            draw_element_border(
                                &mut ops,
                                fonts,
                                layout.x,
                                page_height - layout.y,
                                layout.width,
                                layout.height,
                                style,
                            );
                        }
                    }

                    PageItem::Circle { element, layout } => {
                        if let Some(style) = &element.style {
                            draw_circle(
                                &mut ops,
                                fonts,
                                layout.x,
                                page_height - layout.y,
                                layout.width,
                                layout.height,
                                style,
                            );
                        }
                    }

                    PageItem::Image { element: _, layout } => match &layout.barcode {
                        Some(code) => barcode::draw(&mut ops, fonts, &layout, code, page_height),
                        None => {
                            let _ = render_image(doc, &mut ops, &layout, page_height);
                        }
                    },

                    // Paginator đã tách Grid thành chữ, ảnh, khung và đường kẻ.
                    PageItem::Grid { .. } => {}
                }
            }
            // pdf_pages.push(PdfPage::new(
            //     Unit::px_to_mm(page_width),
            //     Unit::px_to_mm(page_height),
            //     ops,
            // ));
            doc.pages.push(PdfPage::new(
                Unit::px_to_mm(page_width),
                Unit::px_to_mm(page_height),
                ops,
            ));
            progress(json!({
                "message": "",
                "current": start_page + index,
                "total": total_pages,
            }))
        }

        // Ok(pdf_pages)
        Ok(())
    }
}
