use crate::template::tag::break_lines;
use crate::table::style_class_name::class_name_to_style;
use crate::template::expr::{unescape_literal, Scope};
use crate::template::formatter::FORMATTERS;
use crate::template::models::FormatterContext;
use crate::utils::resolve_value;
use crate::{
    fonts::PdfFonts,
    layout::TextLayout,
    models::{ElementStyle, TextElement, TextLayoutResult},
    table::{
        models::{CellPadding, TableCellLayout, TableColumn, TableElement, TableRowLayout},
        table_layout::TableLayoutEngine,
    },
};
use serde_json::Value;
pub struct TableRow;
const DEFAULT_ROW_HEIGHT: f32 = 0.0;
impl TableRow {
    pub fn build_rows<'a>(
        fonts: &PdfFonts,
        page_height: f32,
        table: &TableElement,
        widths: &[f32],
        positions: &[f32],
        start_y: f32,
        data: &'a [Value],
        scope: &Scope<'a>,
        ctx: FormatterContext,
    ) -> Vec<TableRowLayout> {
        let mut rows = Vec::new();

        let mut current_y = start_y;
        for (index, item) in data.iter().enumerate() {
            let item = (item, index);
            // A fixed-row template describes the physical lines of ONE data item.
            // Keep them in one logical row so pagination cannot separate the name
            // from its quantity/price line.
            let mut row = TableRowLayout {
                y: current_y,
                height: 0.0,
                cells: Vec::new(),
            };
            if let Some(fix) = table.fix_row.as_ref().filter(|fix| !fix.data.is_empty()) {
                for row_config in &fix.data {
                    let line = Self::build_row(
                        fonts,
                        page_height,
                        table,
                        &row_config.columns,
                        item,
                        widths,
                        positions,
                        current_y + row.height,
                        scope,
                        ctx.clone(),
                    );
                    row.height += line.height;
                    row.cells.extend(line.cells);
                }
            } else {
                row = Self::build_row(
                    fonts,
                    page_height,
                    table,
                    &table.columns,
                    item,
                    widths,
                    positions,
                    current_y,
                    scope,
                    ctx.clone(),
                );
            }
            current_y += row.height;
            rows.push(row);
        }

        rows
    }

    fn build_row<'a>(
        fonts: &PdfFonts,
        page_height: f32,
        table: &TableElement,
        columns: &[TableColumn],
        item: (&'a Value, usize),
        widths: &[f32],
        positions: &[f32],
        y: f32,
        scope: &Scope<'a>,
        ctx: FormatterContext,
    ) -> TableRowLayout {
        let mut row = TableRowLayout {
            y,

            height: DEFAULT_ROW_HEIGHT,

            cells: Vec::new(),
        };

        let mut index = 0;
        for column in columns {
            if index >= widths.len() || index >= positions.len() {
                break;
            }
            let span = column.col_span.max(1).min(widths.len() - index);
            let mut cell = Self::build_cell(
                column,
                item,
                positions[index],
                y,
                TableLayoutEngine::span_width(widths, index, span),
                &table.style,
                CellPadding::resolve(table.row_padding, CellPadding::ROW),
                scope,
                ctx.clone(),
            );
            cell.col_span = span;
            row.cells.push(cell);
            index += span;
        }
        let row_height = Self::measure_row_height(fonts, page_height, &row.cells, ctx.clone());
        for cell in &mut row.cells {
            cell.height = row_height;
        }
        row.height = row_height;
        row
    }

    fn build_cell<'a>(
        column: &TableColumn,
        item: (&'a Value, usize),
        x: f32,
        y: f32,
        width: f32,
        table_style: &Option<ElementStyle>,
        pad: CellPadding,
        scope: &Scope<'a>,
        ctx: FormatterContext,
    ) -> TableCellLayout {
        let mut style = TableLayoutEngine::merge_style(table_style, &column.body_style);

        if let Some(class_name) = item.0.get("$className").and_then(|v| v.as_str()) {
            if class_name != "" {
                class_name_to_style(class_name, &mut style);
                // println!("class_name={} new style>>{:#?}", class_name, style);
            }
        }

        TableCellLayout {
            x,
            y,
            width,
            height: 0.0,
            pad,
            row_span: 1,
            col_span: 1,
            content: match &column.media {
                // Giá trị của ảnh, mã: không áp định dạng.
                Some(_) => {
                    let raw = TableColumn { format_string: None, ..column.clone() };
                    unescape_literal(&Self::cell_content(&raw, scope, Some(item), ctx)).trim().to_string()
                }
                None => Self::cell_content(column, scope, Some(item), ctx),
            },
            style,
            is_row: true,
            auto_height: column.auto_height.unwrap_or(true),
            lines: None,
            media: column.media.clone(),
        }
    }

    /// Nội dung một ô: trường dữ liệu, hoặc chữ cố định có thể chứa công thức `{…}`.
    /// `item` là dòng dữ liệu đang in, `None` với bảng tự nhập.
    pub fn cell_content<'a>(
        column: &TableColumn,
        scope: &Scope<'a>,
        item: Option<(&'a Value, usize)>,
        ctx: FormatterContext,
    ) -> String {
        let format = &column.format_string;
        if !column.field_name.trim().is_empty() {
            let data = item.map_or(scope.root(), |(v, _)| v);
            let value = resolve_value(data, &column.field_name)
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                .unwrap_or_default();
            let text = Self::apply_format(ctx, value, format);
            return if column.media.is_some() { text } else { break_lines(&text) };
        }
        let content = column.content.clone().unwrap_or_default();
        if !content.contains('{') {
            return Self::apply_format(ctx, content, format);
        }
        if column.media.is_some() {
            return scope.expand_plain(&content, item);
        }
        let number = matches!(
            format.as_deref(),
            Some("SLG" | "GIA_NT" | "GIA" | "TIEN_NT" | "TIEN" | "EXCHANGE_RATE" | "PT")
        );
        scope.expand_cell(&content, item, |text, is_number| {
            // Công thức trả về chữ ("Miễn phí") thì định dạng số, ngày không làm mất chữ.
            if number && !is_number {
                return text.to_string();
            }
            let out = Self::apply_format(ctx.clone(), text.trim().to_string(), format);
            if out.is_empty() && !number { text.to_string() } else { out }
        })
    }

    pub fn apply_format(
        ctx: FormatterContext,
        value: String,
        format_string: &Option<String>,
    ) -> String {
        let Some(format) = format_string.as_deref() else {
            return value;
        };
        if format.trim().is_empty() {
            return value;
        }

        let (formatter, args) = match format {
            "SLG" | "GIA_NT" | "GIA" | "TIEN_NT" | "TIEN" | "EXCHANGE_RATE" | "PT" => (
                "formatNumber",
                vec![
                    Value::from(value.parse::<f64>().unwrap_or(0.0)),
                    Value::String(format.to_string()),
                ],
            ),
            "BOOL" => ("checkbox", vec![Value::String(value)]),
            _ => (
                "formatDate",
                vec![Value::String(value), Value::String(format.to_string())],
            ),
        };

        FORMATTERS.call(&ctx, formatter, &args).unwrap_or_default()
    }

    /// Dòng cao hơn `max` được chia thành nhiều phần, mỗi phần cao không quá `max`:
    /// trước hết tách giữa các dòng in của một bản ghi, sau đó tách giữa các dòng chữ.
    pub fn split_tall_rows(
        fonts: &PdfFonts,
        page_height: f32,
        rows: Vec<TableRowLayout>,
        max: f32,
        ctx: &FormatterContext,
    ) -> Vec<TableRowLayout> {
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            if row.height <= max {
                out.push(row);
                continue;
            }
            // Các ô cùng Y thuộc cùng một dòng in.
            let mut lines = Vec::<TableRowLayout>::new();
            for cell in row.cells {
                match lines.last_mut() {
                    Some(line) if (line.y - cell.y).abs() < 0.01 => line.cells.push(cell),
                    _ => lines.push(TableRowLayout {
                        y: cell.y,
                        height: cell.height,
                        cells: vec![cell],
                    }),
                }
            }
            let mut current: Option<TableRowLayout> = None;
            for line in lines {
                if line.height > max {
                    out.extend(current.take());
                    out.extend(Self::split_line(fonts, page_height, line, max, ctx));
                    continue;
                }
                match current.as_mut() {
                    Some(c) if c.height + line.height <= max => {
                        c.height += line.height;
                        c.cells.extend(line.cells);
                    }
                    _ => {
                        out.extend(current.take());
                        current = Some(line);
                    }
                }
            }
            out.extend(current);
        }
        out
    }

    fn split_line(
        fonts: &PdfFonts,
        page_height: f32,
        line: TableRowLayout,
        max: f32,
        ctx: &FormatterContext,
    ) -> Vec<TableRowLayout> {
        // 3px đệm của khối chữ và phần đệm của ô, như measure_row_height.
        let padding = 3.0 + line.cells.first().map_or(CellPadding::ROW, |c| c.pad).vertical();
        let heights: Vec<Vec<f32>> = line
            .cells
            .iter()
            .map(|cell| {
                if cell.media.is_some() {
                    return Vec::new();
                }
                Self::measure_cell(fonts, page_height, cell, ctx)
                    .lines
                    .iter()
                    .map(|l| l.font_size * crate::text::LINE_HEIGHT)
                    .collect()
            })
            .collect();
        let mut next = vec![0; line.cells.len()];
        let mut out = Vec::new();
        loop {
            let first = out.is_empty();
            let mut part = line.clone();
            part.height = padding;
            for ((cell, from), lines) in part.cells.iter_mut().zip(&mut next).zip(&heights) {
                // Ảnh, mã không tách được: in trọn ở phần đầu.
                if cell.media.is_some() {
                    if !first {
                        cell.content.clear();
                    }
                    part.height = part.height.max(cell.media_height());
                    continue;
                }
                let mut used = 0.0;
                let count = lines[*from..]
                    .iter()
                    .take_while(|h| {
                        used += **h;
                        used <= max - padding
                    })
                    .count()
                    .max(1)
                    .min(lines.len() - *from);
                // Cột tắt tự giãn đã có "…" riêng, chỉ in ở phần đầu.
                cell.lines = if cell.auto_height || *from > 0 {
                    Some((*from, count))
                } else {
                    None
                };
                let height: f32 = lines[*from..*from + count].iter().sum();
                part.height = part.height.max(height + padding);
                *from += count;
            }
            for cell in &mut part.cells {
                cell.height = part.height;
            }
            out.push(part);
            if next.iter().zip(&heights).all(|(n, h)| *n >= h.len()) {
                return out;
            }
        }
    }

    /// Dàn chữ của một ô với đúng bề rộng khi in.
    pub fn measure_cell(
        fonts: &PdfFonts,
        page_height: f32,
        cell: &TableCellLayout,
        ctx: &FormatterContext,
    ) -> TextLayoutResult {
        let text = TextElement {
            name: None,
            x: 0.0,
            y: 0.0,
            // Match TableRenderer's horizontal inset when wrapping text.
            width: cell.inner_width(),
            height: 0.0,
            content: cell.content.clone(),
            field_name: None,
            style: Some(cell.style.clone()),
            auto_height: Some(true),
            visible_if: None,
        };

        let mut layout = TextLayout::layout_cell(fonts, page_height, &text, ctx.clone());

        // Cột tắt tự giãn chỉ giữ chỗ cho một dòng chữ.
        if !cell.auto_height && layout.lines.len() > 1 {
            layout.height -= TextLayout::lines_height(&layout.lines[1..]);
            layout.lines.truncate(1);
        }
        layout
    }

    fn measure_row_height(
        fonts: &PdfFonts,
        page_height: f32,
        cells: &[TableCellLayout],
        ctx: FormatterContext,
    ) -> f32 {
        let mut max_height = DEFAULT_ROW_HEIGHT;

        for cell in cells {
            if cell.media.is_some() {
                max_height = max_height.max(cell.media_height());
                continue;
            }
            let layout = Self::measure_cell(fonts, page_height, cell, &ctx);

            // padding trên + dưới
            let cell_height = layout.height + cell.pad.vertical();

            max_height = max_height.max(cell_height);
        }

        max_height
    }
}
