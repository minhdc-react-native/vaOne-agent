use crate::fonts::PdfFonts;
use crate::models::{TextElement, TextLayoutResult, TextLine, TextRun};
use crate::template::{
    evaluator::Evaluator, models::FormatterContext, parser::Parser, tag::LINE_BREAK,
    tokenizer::Tokenizer,
};
use crate::text::LINE_HEIGHT;
use crate::utils::{resolve_value, Unit};
use serde_json::{Map, Value};
use ttf_parser::Face;

/// Phần đệm dưới dòng chữ cuối khi tính chiều cao một khối chữ.
const TEXT_PADDING_Y: f32 = 3.0;

pub struct TextLayout;

impl TextLayout {
    fn measure_width(face: &Face, text: &str, font_size_px: f32) -> f32 {
        // lines.push(TextLine {
        //     runs: Parser::parse(&tokens, &data),
        //     width,
        // });

        let units_per_em = face.units_per_em() as f32;
        let mut width_units = 0.0;
        for ch in text.chars() {
            if let Some(em) = crate::checkbox::width(ch) {
                width_units += em * units_per_em;
                continue;
            }
            if let Some(glyph) = face.glyph_index(ch) {
                if let Some(advance) = face.glyph_hor_advance(glyph) {
                    width_units += advance as f32;
                }
            }
        }

        let font_size_pt = Unit::px_to_pt(font_size_px).0;

        let width_pt = width_units * font_size_pt / units_per_em;

        Unit::pt_to_px(width_pt)
    }

    pub fn measure_string(
        fonts: &PdfFonts,
        text: &str,
        font_size_px: f32,
        bold: bool,
        italic: bool,
    ) -> f32 {
        let pdf_font = if bold {
            &fonts.bold
        } else if italic {
            &fonts.italic
        } else {
            &fonts.regular
        };

        let face = match pdf_font.face() {
            Some(face) => face,
            None => return 0.0,
        };

        Self::measure_width(face, text, font_size_px)
    }

    pub fn measure_text_bbox(face: &Face, text: &str, font_size_px: f32) -> (f32, f32, f32) {
        let units_per_em = face.units_per_em() as f32;

        let mut width_units = 0.0;

        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;

        for ch in text.chars() {
            let Some(glyph) = face.glyph_index(ch) else {
                continue;
            };

            if let Some(advance) = face.glyph_hor_advance(glyph) {
                width_units += advance as f32;
            }

            if let Some(bbox) = face.glyph_bounding_box(glyph) {
                min_y = min_y.min(bbox.y_min as f32);
                max_y = max_y.max(bbox.y_max as f32);
            }
        }

        if min_y == f32::MAX {
            return (0.0, 0.0, 0.0);
        }

        /*
         * Giữ đúng cách convert giống measure_width()
         */
        let font_size_pt = Unit::px_to_pt(font_size_px).0;

        let scale = font_size_pt / units_per_em;

        let width_pt = width_units * scale;

        let min_y_pt = min_y * scale;
        let max_y_pt = max_y * scale;

        let width_px = Unit::pt_to_px(width_pt);

        let min_y_px = Unit::pt_to_px(min_y_pt);

        let max_y_px = Unit::pt_to_px(max_y_pt);

        (width_px, min_y_px, max_y_px)
    }

    /// Đo chiều rộng của TextElement (giữ tương thích code cũ)
    pub fn measure_text(fonts: &PdfFonts, item: &TextElement) -> f32 {
        let font_weight = item.style.as_ref().and_then(|s| s.font_weight.as_deref());

        let bold = matches!(font_weight, Some(w) if w.eq_ignore_ascii_case("bold"));

        // Sau này nếu có fontStyle thì sửa tại đây
        let italic = false;

        Self::measure_string(fonts, &item.content, fonts.font_size(item), bold, italic)
    }

    pub fn calc_x(item: &TextElement, line_width: f32, align: &str) -> f32 {
        match align {
            "center" => item.x + (item.width - line_width) / 2.0,

            "right" => item.x + item.width - line_width,

            _ => item.x,
        }
    }

    pub fn calc_y(
        fonts: &PdfFonts,
        page_height: f32,
        item: &TextElement,
        layout: &TextLayoutResult,
    ) -> f32 {
        let first = layout.lines.first().map(|line| line.font_size);
        let baseline_px = Self::ascent(fonts, item, first.unwrap_or(fonts.font_size(item)));

        let offset = Self::vertical_offset(item, layout);

        page_height - layout.y - offset - baseline_px
    }

    /// Khoảng từ đỉnh dòng xuống đường chân chữ.
    pub fn ascent(fonts: &PdfFonts, item: &TextElement, font_size: f32) -> f32 {
        let font = fonts.font(item);
        let face = font.face().expect("Cannot parse font");
        let baseline_pt =
            face.ascender() as f32 * Unit::px_to_pt(font_size).0 / face.units_per_em() as f32;
        Unit::pt_to_px(baseline_pt)
    }

    pub fn lines_height(lines: &[TextLine]) -> f32 {
        lines.iter().map(|line| line.font_size * LINE_HEIGHT).sum()
    }

    pub fn wrap_text(
        fonts: &PdfFonts,
        item: &TextElement,
        data: &Value,
        ctx: FormatterContext,
    ) -> TextLayoutResult {
        Self::wrap(fonts, item, data, ctx, false)
    }

    /// `cell`: chữ trong ô của bảng, đo đúng nét đậm, nghiêng sẽ vẽ. Đo theo nét
    /// thường thì chữ đậm rộng hơn khung và tràn qua viền ô.
    fn wrap(
        fonts: &PdfFonts,
        item: &TextElement,
        data: &Value,
        ctx: FormatterContext,
        cell: bool,
    ) -> TextLayoutResult {
        let font_size = fonts.font_size(item);
        let style = item.style.as_ref().filter(|_| cell);
        let bold = style.is_some_and(|s| s.font_weight.as_deref() == Some("bold"));
        let italic = style.is_some_and(|s| s.font_style.as_deref() == Some("italic"));
        // Ô chữ đậm được dùng trọn bề rộng để các từ vốn vừa khung không bị ngắt giữa chừng.
        let max_width = if bold { item.width } else { item.width - 4.0 };

        let tokens = Tokenizer::tokenize(&item.content);
        // if item.name.as_deref() == Some("text_71j4") {
        //     println!("element={:#?} tokens={:#?}  data={:#?}", item, tokens, data);
        // }
        let mut runs = Parser::parse(&tokens, data, ctx);
        let mark_style = item.style.as_ref().and_then(|s| s.mark_style.as_deref());
        for run in &mut runs {
            crate::checkbox::apply_style(&mut run.text, mark_style);
            run.style.bold |= bold;
            run.style.italic |= italic;
        }

        let words = Self::split_runs(runs);

        let mut lines = Vec::<TextLine>::new();
        let mut current_runs = Vec::<TextRun>::new();
        let mut current_width = 0.0;
        // Khoảng trắng ngay sau <br> không tính là chữ của dòng mới.
        let mut after_break = false;

        let make_line = |runs: Vec<TextRun>, width: f32| TextLine {
            font_size: runs
                .iter()
                .map(|run| run.style.font_size.unwrap_or(font_size))
                .reduce(f32::max)
                .unwrap_or(font_size),
            runs,
            width,
        };

        for run in words {
            if run.text.starts_with(LINE_BREAK) {
                while current_runs
                    .last()
                    .is_some_and(|run| run.text.trim().is_empty())
                {
                    current_runs.pop();
                }
                let width = current_runs
                    .iter()
                    .map(|run| Self::measure_run_width(fonts, run, font_size))
                    .sum();
                let mut line = make_line(std::mem::take(&mut current_runs), width);
                if line.runs.is_empty() {
                    line.font_size = run.style.font_size.unwrap_or(font_size);
                }
                lines.push(line);
                current_width = 0.0;
                after_break = true;
                continue;
            }
            if after_break && run.text.trim().is_empty() {
                continue;
            }
            after_break = false;

            let width = Self::measure_run_width(fonts, &run, font_size);

            // Từ quá dài -> cắt theo ký tự
            let pieces = if width <= max_width {
                vec![(run, width)]
            } else {
                Self::split_run_by_char(run)
                    .into_iter()
                    .map(|ch| {
                        let width = Self::measure_run_width(fonts, &ch, font_size);
                        (ch, width)
                    })
                    .collect()
            };

            for (piece, width) in pieces {
                if current_width + width <= max_width {
                    current_width += width;
                    current_runs.push(piece);
                    continue;
                }
                if !current_runs.is_empty() {
                    lines.push(make_line(std::mem::take(&mut current_runs), current_width));
                }
                current_runs = vec![piece];
                current_width = width;
            }
        }

        if !current_runs.is_empty() {
            lines.push(make_line(current_runs, current_width));
        }

        if cell {
            Self::trim_breaks(fonts, &mut lines, font_size);
        }

        let real_width = lines.iter().map(|l| l.width).fold(0.0_f32, f32::max);

        let line_height = font_size * LINE_HEIGHT;
        let auto_height = item.auto_height.unwrap_or(false);

        let height = if auto_height {
            Self::lines_height(&lines) + TEXT_PADDING_Y
        } else {
            item.height
        };

        TextLayoutResult {
            height,
            x: item.x,
            y: item.y,
            content_height: item.height,
            content_width: item.width,
            width: real_width,
            line_height,
            lines,
            base_y: 0.0,
            visible: None,
        }
    }

    /// Bỏ khoảng trắng ở chỗ ngắt dòng, nếu không dòng căn giữa, căn phải bị lệch.
    /// Dòng toàn khoảng trắng thì giữ.
    fn trim_breaks(fonts: &PdfFonts, lines: &mut [TextLine], font_size: f32) {
        let count = lines.len();
        for (index, line) in lines.iter_mut().enumerate() {
            let inked = |run: &TextRun| !run.text.trim().is_empty();
            let Some(first) = line.runs.iter().position(inked) else {
                continue;
            };
            let last = line.runs.iter().rposition(inked).unwrap_or(first);
            if index + 1 < count {
                line.runs.truncate(last + 1);
            }
            if index > 0 {
                line.runs.drain(..first);
            }
            line.width = line.runs.iter().map(|run| Self::measure_run_width(fonts, run, font_size)).sum();
        }
    }

    /// Bỏ các dòng không vừa `item.height` (luôn giữ ít nhất một dòng) và thêm
    /// "…" vào cuối dòng còn lại.
    pub fn clip_to_height(fonts: &PdfFonts, item: &TextElement, layout: &mut TextLayoutResult) {
        let room = item.height - TEXT_PADDING_Y + 0.01 * layout.line_height;
        let mut used = 0.0;
        let max_lines = layout
            .lines
            .iter()
            .take_while(|line| {
                used += line.font_size * LINE_HEIGHT;
                used <= room
            })
            .count()
            .max(1);
        if layout.lines.len() <= max_lines {
            return;
        }
        layout.lines.truncate(max_lines);

        let font_size = fonts.font_size(item);
        let max_width = item.width - 4.0;
        let Some(line) = layout.lines.last_mut() else {
            return;
        };
        let Some(mut ellipsis) = line.runs.last().cloned() else {
            return;
        };
        ellipsis.text = "…".to_string();
        let ellipsis_width = Self::measure_run_width(fonts, &ellipsis, font_size);

        while !line.runs.is_empty() {
            let width: f32 = line
                .runs
                .iter()
                .map(|run| Self::measure_run_width(fonts, run, font_size))
                .sum();
            let ends_with_space = line
                .runs
                .last()
                .is_some_and(|run| run.text.ends_with(char::is_whitespace));
            if !ends_with_space && width + ellipsis_width <= max_width {
                break;
            }
            if let Some(last) = line.runs.last_mut() {
                last.text.pop();
            }
            line.runs.retain(|run| !run.text.is_empty());
        }

        line.runs.push(ellipsis);
        line.width = line
            .runs
            .iter()
            .map(|run| Self::measure_run_width(fonts, run, font_size))
            .sum();
    }

    fn measure_run_width(fonts: &PdfFonts, run: &TextRun, default_font_size: f32) -> f32 {
        let font = fonts.font_by_style(run.style.bold, run.style.italic);

        let face = font.face().expect("Cannot parse font");

        let size = run.style.font_size.unwrap_or(default_font_size);

        Self::measure_width(face, &run.text, size)
    }

    fn split_runs(runs: Vec<TextRun>) -> Vec<TextRun> {
        let mut out = Vec::new();

        for run in runs {
            let mut current = String::new();

            for ch in run.text.chars() {
                if ch.is_whitespace() {
                    if !current.is_empty() {
                        let mut r = run.clone();
                        r.text = std::mem::take(&mut current);
                        out.push(r);
                    }

                    let mut r = run.clone();
                    r.text = ch.to_string();
                    out.push(r);
                } else {
                    current.push(ch);
                }
            }

            if !current.is_empty() {
                let mut r = run.clone();
                r.text = current;
                out.push(r);
            }
        }

        out
    }

    fn split_run_by_char(run: TextRun) -> Vec<TextRun> {
        run.text
            .chars()
            .map(|ch| {
                let mut r = run.clone();
                r.text = ch.to_string();
                r
            })
            .collect()
    }

    /// Khoảng đẩy chữ xuống theo `verticalAlign`.
    ///
    /// Text tự giãn chiều cao thì khung luôn vừa chữ nên không còn chỗ để căn.
    fn vertical_offset(item: &TextElement, layout: &TextLayoutResult) -> f32 {
        if item.auto_height.unwrap_or(false) {
            return 0.0;
        }

        let content_height = Self::lines_height(&layout.lines) + TEXT_PADDING_Y;
        let free = item.height - content_height;

        match item
            .style
            .as_ref()
            .and_then(|style| style.vertical_align.as_deref())
        {
            Some("middle") => free / 2.0,
            Some("bottom") => free,
            _ => 0.0,
        }
    }

    pub fn build_context(data: &Value, source: &str, target: &str, watch: &[String]) -> Value {
        let mut map = Map::new();

        let value = resolve_value(data, source).unwrap_or(Value::Null);

        Self::insert_nested(&mut map, source, value.clone());
        Self::insert_nested(&mut map, target, value);

        for field in watch {
            let value = resolve_value(data, field).unwrap_or(Value::Null);
            Self::insert_nested(&mut map, field, value);
        }

        Value::Object(map)
    }

    fn insert_nested(map: &mut Map<String, Value>, path: &str, value: Value) {
        let parts: Vec<&str> = path.split('.').collect();

        fn helper(current: &mut Map<String, Value>, parts: &[&str], value: Value) {
            if parts.len() == 1 {
                current.insert(parts[0].to_string(), value);
                return;
            }

            let entry = current
                .entry(parts[0].to_string())
                .or_insert_with(|| Value::Object(Map::new()));

            match entry {
                Value::Object(obj) => helper(obj, &parts[1..], value),
                _ => {
                    // Nếu key đã tồn tại nhưng không phải Object thì ghi đè
                    let mut obj = Map::new();
                    helper(&mut obj, &parts[1..], value);
                    *entry = Value::Object(obj);
                }
            }
        }

        helper(map, &parts, value);
    }

    /// Dàn chữ trong một ô của bảng.
    pub fn layout_cell(
        fonts: &PdfFonts,
        page_height: f32,
        item: &TextElement,
        ctx: FormatterContext,
    ) -> TextLayoutResult {
        let mut result = Self::wrap(fonts, item, &Value::Object(Map::new()), ctx, true);
        result.base_y = Self::calc_y(fonts, page_height, item, &result);
        result
    }

    pub fn layout(
        fonts: &PdfFonts,
        page_height: f32,
        item: &TextElement,
        data: &Value,
        ctx: FormatterContext,
    ) -> TextLayoutResult {
        let mut result = Self::wrap_text(fonts, item, data, ctx);
        result.base_y = Self::calc_y(fonts, page_height, item, &result);
        result
    }
}
