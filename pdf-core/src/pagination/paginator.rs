use crate::{
    models::*,
    pagination::{
        grid_layout::GridLayout,
        page::PageLayout,
        plan::{plan_pages, PlanItem},
    },
    table::models::{TableElement, TableLayoutResult},
};
#[derive(Debug, Clone)]
pub enum PageItem {
    Text {
        element: TextElement,
        layout: TextLayoutResult,
    },

    Table {
        element: TableElement,
        layout: TableLayoutResult,
    },

    Line {
        element: LRCElement,
        layout: LRCElement,
    },

    Rect {
        element: LRCElement,
        layout: LRCElement,
    },

    Circle {
        element: LRCElement,
        layout: LRCElement,
    },

    Image {
        element: LRCElement,
        layout: LRCElement,
    },

    Grid {
        element: GridElement,
        layout: GridLayout,
    },
}

impl PageItem {
    pub fn visible(&self) -> bool {
        match self {
            Self::Text { layout, .. } => layout.visible.unwrap_or(true),
            Self::Table { layout, .. } => layout.visible.unwrap_or(true),
            Self::Line { layout, .. }
            | Self::Rect { layout, .. }
            | Self::Circle { layout, .. }
            | Self::Image { layout, .. } => layout.visible.unwrap_or(true),
            Self::Grid { layout, .. } => layout.visible,
        }
    }

    pub fn style(&self) -> Option<&ElementStyle> {
        match self {
            Self::Text { element, .. } => element.style.as_ref(),
            Self::Table { element, .. } => element.style.as_ref(),
            Self::Line { element, .. }
            | Self::Rect { element, .. }
            | Self::Circle { element, .. }
            | Self::Image { element, .. } => element.style.as_ref(),
            Self::Grid { element, .. } => element.style.as_ref(),
        }
    }

    /// Khung trong thiết kế: x, y, rộng, cao.
    fn design_box(&self) -> (f32, f32, f32, f32) {
        match self {
            Self::Text { element: e, .. } => (e.x, e.y, e.width, e.height),
            Self::Table { element: e, .. } => (e.x, e.y, e.width, e.height),
            Self::Line { element: e, .. }
            | Self::Rect { element: e, .. }
            | Self::Circle { element: e, .. }
            | Self::Image { element: e, .. } => (e.x, e.y, e.width, e.height),
            Self::Grid { element: e, .. } => (e.x, e.y, e.width, e.height),
        }
    }

    pub fn width(&self) -> f32 {
        self.design_box().2
    }

    /// Chiều cao thật khi in.
    pub fn height(&self) -> f32 {
        match self {
            Self::Text { layout, .. } => layout.height,
            Self::Table { layout, .. } => layout.header_height() + layout.rows_height(),
            Self::Line { layout, .. }
            | Self::Rect { layout, .. }
            | Self::Circle { layout, .. }
            | Self::Image { layout, .. } => layout.height,
            Self::Grid { layout, .. } => layout.units.iter().map(|u| u.height).sum(),
        }
    }

    pub fn fix_position(&self) -> bool {
        self.style().map_or(false, ElementStyle::fix_position)
    }

    /// Đặt đối tượng vào vị trí in. Khung, nền của chữ đi cùng chữ và cao theo chữ.
    pub fn move_to(&mut self, x: f32, y: f32) {
        match self {
            Self::Text { element, layout } => {
                element.x = x;
                element.y = y;
                layout.x = x;
                layout.y = y;
                if element.auto_height.unwrap_or(false) {
                    element.height = layout.height;
                }
            }
            Self::Line { layout, .. }
            | Self::Rect { layout, .. }
            | Self::Circle { layout, .. }
            | Self::Image { layout, .. } => {
                layout.x = x;
                layout.y = y;
            }
            // Bảng và Grid được đặt theo từng phần, xem Paginator.
            Self::Table { .. } | Self::Grid { .. } => {}
        }
    }

    fn move_down(&mut self, dy: f32) {
        let (x, y) = match self {
            Self::Text { layout, .. } => (layout.x, layout.y),
            Self::Line { layout, .. }
            | Self::Rect { layout, .. }
            | Self::Circle { layout, .. }
            | Self::Image { layout, .. } => (layout.x, layout.y),
            Self::Table { .. } | Self::Grid { .. } => return,
        };
        self.move_to(x, y + dy);
    }

    fn plan(&self) -> PlanItem {
        let (x, y, width, height) = self.design_box();
        let (rows, header) = match self {
            Self::Table { layout, .. } => (
                Some(layout.rows.iter().map(|r| r.height).collect()),
                layout.header_height(),
            ),
            Self::Grid { layout, .. } => {
                (Some(layout.units.iter().map(|u| u.height).collect()), 0.0)
            }
            _ => (None, 0.0),
        };
        PlanItem {
            x,
            y,
            width,
            height,
            actual: self.height(),
            rows,
            header,
            content: matches!(
                self,
                Self::Text { .. } | Self::Table { .. } | Self::Grid { .. }
            ),
            visible: self.visible(),
            fixed: self.fix_position() && !matches!(self, Self::Table { .. }),
            floating: self.fix_position() && matches!(self, Self::Table { .. }),
            group: self.style().and_then(|s| s.keep_group.clone()),
        }
    }
}
pub struct Paginator;

impl Paginator {
    /// `items` đã xếp theo Y. Trả về các trang và chiều cao trang (giấy cuộn cắt
    /// theo nội dung).
    pub fn paginate(
        items: Vec<PageItem>,
        _page_width: f32,
        page_height: f32,
        continuous: bool,
        margins: FlowMargins,
    ) -> anyhow::Result<(Vec<PageLayout>, f32)> {
        let plan: Vec<PlanItem> = items.iter().map(PageItem::plan).collect();
        let slots = plan_pages(&plan, page_height, continuous, margins);

        let mut pages = Vec::<PageLayout>::new();
        let mut max_bottom = 0.0_f32;
        let count = slots.iter().flatten().map(|s| s.page + 1).max();
        for index in 0..count.unwrap_or(0) {
            pages.push(PageLayout::new(index));
        }

        for (item, slots) in items.into_iter().zip(slots) {
            match item {
                PageItem::Table { element, layout } => {
                    let template = layout.empty_body();
                    let mut rows = layout.rows.into_iter();
                    for slot in slots {
                        let mut table = template.clone();
                        table.translate_y(slot.y - table.y);
                        for row in rows.by_ref().take(slot.to - slot.from) {
                            table.push_row(row);
                        }
                        if table.headers.is_empty() && table.rows.is_empty() {
                            continue;
                        }
                        table.recalc_height();
                        max_bottom = max_bottom.max(table.bottom());
                        let mut element = element.clone();
                        element.y = table.y;
                        element.height = table.height;
                        pages[slot.page].push(PageItem::Table {
                            element,
                            layout: table,
                        });
                    }
                }
                PageItem::Grid { layout, .. } => {
                    let mut units = layout.units.into_iter();
                    for slot in slots {
                        let mut y = slot.y;
                        for unit in units.by_ref().take(slot.to - slot.from) {
                            for mut child in unit.items {
                                child.move_down(y);
                                pages[slot.page].push(child);
                            }
                            y += unit.height;
                        }
                        max_bottom = max_bottom.max(y);
                    }
                }
                mut item => {
                    for slot in slots {
                        let x = item.design_box().0;
                        item.move_to(x, slot.y);
                        max_bottom = max_bottom.max(slot.y + item.height());
                        pages[slot.page].push(item.clone());
                    }
                }
            }
        }

        let height = if continuous {
            max_bottom + margins.bottom
        } else {
            page_height
        };
        Ok((pages, height))
    }
}
