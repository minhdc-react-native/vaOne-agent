use crate::fonts::PdfFonts;
use crate::models::{ElementStyle, TextRun};
use crate::table::models::{
    CellPadding, TableCellLayout, TableElement, TableHeaderCell, TableLayoutResult, TableRowLayout,
};
use crate::table::table_row::TableRow;
use crate::template::{expr::Scope, models::FormatterContext};
use crate::utils::{get_formatter_context, resolve_array_table};
use serde_json::Value;
pub struct TableLayoutEngine;

const DEFAULT_HEADER_HEIGHT: f32 = 24.0;

impl TableLayoutEngine {
    /// Build layout table.
    ///
    /// Phần này mới chỉ:
    /// - tính width các cột
    /// - tính vị trí X
    /// - khởi tạo các dòng header
    ///
    /// Chưa sinh CellLayout.
    pub fn build(
        fonts: &PdfFonts,
        page_height: f32,
        table: &TableElement,
        data: &Value,
        ctx: FormatterContext,
    ) -> TableLayoutResult {
        let widths = Self::calc_column_widths(table);

        let positions = Self::calc_column_positions(table.x, &widths);

        let mut headers = Vec::new();
        let mut rows = Vec::new();
        let scope = Scope::new(data, &ctx);

        //----------------------------------------------------
        // Header
        //----------------------------------------------------

        if !table.field_name.as_deref().unwrap_or("").trim().is_empty() {
            let header = Self::build_header_rows(fonts, page_height, table, &widths, &positions, &scope, &ctx);
            headers.extend(header.clone());
        } else {
            let fix = Self::build_fix_rows(table, &widths, &positions, rows.len(), data, &scope);
            rows.extend(fix);
        }

        //----------------------------------------------------
        // FixRow
        //----------------------------------------------------

        //----------------------------------------------------

        let header_height: f32 = headers
            .iter()
            .map(|row| {
                row.cells
                    .iter()
                    .map(|cell| cell.height)
                    .min_by(|a, b| a.partial_cmp(b).unwrap())
                    .unwrap_or(0.0)
            })
            .sum();

        let field = table
            .field_name
            .as_deref()
            .expect("Table field_name is required");

        let context = resolve_array_table(&data, field);

        let body = TableRow::build_rows(
            fonts,
            page_height,
            table,
            &widths,
            &positions,
            table.y + header_height,
            context,
            &scope,
            ctx,
        );
        // println!("table.columns={:#?}", table.columns);
        // if let Some(row) = body.clone().get(1) {
        //     println!("row = {:#?}", row);
        // }

        rows.extend(body);

        let height = header_height + rows.iter().map(|r| r.height).sum::<f32>();

        TableLayoutResult {
            x: table.x,
            y: table.y,
            width: table.width,

            height,
            headers,
            rows,
            visible: Some(true),
        }
    }

    //------------------------------------------------------------------
    // Width
    //------------------------------------------------------------------

    pub fn calc_column_widths(table: &TableElement) -> Vec<f32> {
        let mut result = Vec::new();

        let mut fixed = 0f32;

        let mut auto = Vec::<usize>::new();

        for (idx, col) in table.columns.iter().enumerate() {
            match Self::parse_width(&col.width) {
                Some(v) => {
                    result.push(v);
                    fixed += v;
                }
                None => {
                    result.push(0.0);
                    auto.push(idx);
                }
            }
        }

        if !auto.is_empty() {
            let remain = (table.width - fixed).max(0.0);

            let auto_width = remain / auto.len() as f32;

            for idx in auto {
                result[idx] = auto_width;
            }
        }

        result
    }

    //------------------------------------------------------------------
    // Column X
    //------------------------------------------------------------------

    pub fn calc_column_positions(start_x: f32, widths: &[f32]) -> Vec<f32> {
        let mut result = Vec::with_capacity(widths.len());

        let mut x = start_x;

        for w in widths {
            result.push(x);
            x += *w;
        }

        result
    }

    //------------------------------------------------------------------
    // Width helper
    //------------------------------------------------------------------

    fn parse_width(value: &Value) -> Option<f32> {
        match value {
            Value::Number(v) => v.as_f64().map(|v| v as f32),

            Value::String(s) => {
                let s = s.trim().to_lowercase();

                if s == "auto" {
                    return None;
                }

                if s.ends_with("px") {
                    return s.replace("px", "").parse::<f32>().ok();
                }

                s.parse::<f32>().ok()
            }

            _ => None,
        }
    }

    //------------------------------------------------------------------
    // Span helper
    //------------------------------------------------------------------

    pub fn span_width(widths: &[f32], column: usize, span: usize) -> f32 {
        widths.iter().skip(column).take(span).sum()
    }

    //------------------------------------------------------------------
    // Merge Style
    //------------------------------------------------------------------

    pub fn merge_style(
        element_style: &Option<ElementStyle>,
        cell: &Option<ElementStyle>,
    ) -> ElementStyle {
        let mut style = cell.clone().unwrap_or_default();

        if let Some(e) = element_style {
            if style.background_color.is_none() {
                style.background_color = e.background_color.clone();
            }

            if style.color.is_none() {
                style.color = e.color.clone();
            }

            if style.font_family.is_none() {
                style.font_family = e.font_family.clone();
            }

            if style.font_size.is_none() {
                style.font_size = e.font_size;
            }

            if style.font_weight.is_none() {
                style.font_weight = e.font_weight.clone();
            }

            if style.font_style.is_none() {
                style.font_style = e.font_style.clone();
            }

            if style.text_align.is_none() {
                style.text_align = e.text_align.clone();
            }

            if style.vertical_align.is_none() {
                style.vertical_align = e.vertical_align.clone();
            }

            if style.border_color.is_none() {
                style.border_color = e.border_color.clone();
            }

            if style.border_width.is_none() {
                style.border_width = e.border_width;
            }

            if style.border_style.is_none() {
                style.border_style = e.border_style.clone();
            }

            if style.padding.is_none() {
                style.padding = e.padding;
            }

            if style.opacity.is_none() {
                style.opacity = e.opacity;
            }
        }

        style
    }

    //------------------------------------------------------------------
    // TextRun
    //------------------------------------------------------------------

    pub fn build_runs(text: impl Into<String>) -> Vec<TextRun> {
        vec![TextRun {
            text: text.into(),
            style: Default::default(),
            color: None,
            size: None,
        }]
    }

    /// Mỗi tầng cao ít nhất 24px, chữ nhiều dòng thì tầng tự cao thêm.
    fn build_header_rows(
        fonts: &PdfFonts,
        page_height: f32,
        table: &TableElement,
        widths: &[f32],
        positions: &[f32],
        scope: &Scope,
        ctx: &FormatterContext,
    ) -> Vec<TableRowLayout> {
        let header_rows: Vec<Vec<TableHeaderCell>> = if table.header_layout.is_empty() {
            vec![table
                .columns
                .iter()
                .map(|col| TableHeaderCell {
                    content: col.header.clone(),
                    col_span: 1,
                    row_span: 1,
                    style: col.header_style.clone(),
                })
                .collect()]
        } else {
            table.header_layout.clone()
        };
        let row_count = header_rows.len();
        let col_count = table.columns.len();
        let pad = CellPadding::resolve(table.header_padding, CellPadding::HEADER);

        //--------------------------------------------------
        // Xếp ô vào cột, bỏ qua các cột đã bị ô gộp chiếm
        //--------------------------------------------------
        let mut taken = vec![vec![false; col_count]; row_count];
        let mut rows = Vec::<Vec<TableCellLayout>>::new();
        for (row_index, row) in header_rows.iter().enumerate() {
            let mut cells = Vec::new();
            let mut col = 0usize;
            for cell in row {
                let col_span = cell.col_span.max(1);
                let row_span = cell.row_span.max(1);
                while col < col_count && taken[row_index][col] {
                    col += 1;
                }
                if col >= col_count {
                    break;
                }
                for line in taken.iter_mut().skip(row_index).take(row_span) {
                    for slot in line.iter_mut().skip(col).take(col_span) {
                        *slot = true;
                    }
                }

                let mut style = Self::merge_style(&table.style, &cell.style);
                // Căn dọc chung của bảng chỉ dành cho dòng dữ liệu, tiêu đề có căn riêng.
                style.vertical_align = cell
                    .style
                    .as_ref()
                    .and_then(|s| s.vertical_align.clone())
                    .or_else(|| Some("middle".to_string()));

                cells.push(TableCellLayout {
                    x: positions[col],
                    y: 0.0,
                    width: Self::span_width(widths, col, col_span),
                    height: 0.0,
                    pad,
                    content: if cell.content.contains('{') {
                        scope.expand_cell(&cell.content, None, |text, _| text.to_string())
                    } else {
                        cell.content.clone()
                    },
                    style,
                    row_span,
                    col_span,
                    is_row: false,
                    auto_height: true,
                    lines: None,
                    media: None,
                });
                col += col_span;
            }
            rows.push(cells);
        }

        //--------------------------------------------------
        // Chiều cao từng tầng. Ô gộp tầng cần thêm chỗ thì tầng cuối của nó cao lên.
        //--------------------------------------------------
        let mut tiers = vec![DEFAULT_HEADER_HEIGHT; row_count];
        let span_height = |tiers: &[f32], row: usize, span: usize| {
            let inside = &tiers[row..(row + span).min(row_count)];
            inside.iter().sum::<f32>() + (span - inside.len()) as f32 * DEFAULT_HEADER_HEIGHT
        };
        for spanning in [false, true] {
            for (r, cells) in rows.iter().enumerate() {
                for cell in cells.iter().filter(|c| (c.row_span > 1) == spanning) {
                    let text = TableRow::measure_cell(fonts, page_height, cell, ctx).height + pad.vertical();
                    let have = span_height(&tiers, r, cell.row_span);
                    // 3px là phần đệm: chữ vẫn vừa thì giữ nguyên chiều cao như trước.
                    if text - 3.0 > have + 0.01 {
                        tiers[(r + cell.row_span).min(row_count) - 1] += text - have;
                    }
                }
            }
        }

        let mut y = table.y;
        rows.into_iter()
            .enumerate()
            .map(|(r, mut cells)| {
                for cell in &mut cells {
                    cell.y = y;
                    cell.height = span_height(&tiers, r, cell.row_span);
                }
                let row = TableRowLayout {
                    y,
                    height: cells.iter().map(|c| c.height).fold(tiers[r], f32::max),
                    cells,
                };
                y += tiers[r];
                row
            })
            .collect()
    }

    fn build_fix_rows(
        table: &TableElement,

        widths: &[f32],

        _positions: &[f32],

        start_row: usize,
        data: &Value,
        scope: &Scope,
    ) -> Vec<TableRowLayout> {
        let mut rows = Vec::new();

        let Some(fix) = &table.fix_row else {
            return rows;
        };
        let ctx: FormatterContext = get_formatter_context(data);
        // Dòng của bảng tự nhập luôn cao cố định nên chỉ nhận đệm trái, phải.
        let pad = CellPadding { top: 0.0, bottom: 0.0, ..CellPadding::resolve(table.row_padding, CellPadding::ROW) };
        for (r, row_cfg) in fix.data.iter().enumerate() {
            let y = table.y + (start_row + r) as f32 * DEFAULT_HEADER_HEIGHT;

            let mut row = TableRowLayout {
                y,

                height: DEFAULT_HEADER_HEIGHT,

                cells: Vec::new(),
            };

            let mut x = table.x;

            for (i, col) in row_cfg.columns.iter().enumerate() {
                let width = widths[i];

                let mut style = Self::merge_style(&table.style, &col.body_style);
                style
                    .vertical_align
                    .get_or_insert_with(|| "middle".to_string());

                row.cells.push(TableCellLayout {
                    x,

                    y,

                    width,

                    height: DEFAULT_HEADER_HEIGHT,
                    pad,

                    content: TableRow::cell_content(col, scope, None, ctx.clone()),

                    style,

                    row_span: 1,

                    col_span: 1,
                    is_row: false,
                    auto_height: true,
                    lines: None,
                    media: None,
                });

                x += width;
            }

            rows.push(row);
        }

        rows
    }
}
