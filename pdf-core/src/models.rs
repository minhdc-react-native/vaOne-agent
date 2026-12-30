use crate::table::models::TableElement;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Option<String>,
    pub font_size: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct TextRun {
    pub text: String,

    pub style: TextStyle,

    pub color: Option<String>,

    pub size: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct TextLine {
    pub runs: Vec<TextRun>,
    pub width: f32,
    /// Cỡ chữ lớn nhất trong dòng, quyết định chiều cao của dòng.
    pub font_size: f32,
}
#[derive(Debug, Clone)]
pub struct TextLayoutResult {
    pub lines: Vec<TextLine>,
    pub content_width: f32,
    pub content_height: f32,
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub line_height: f32,
    pub base_y: f32,
    pub visible: Option<bool>,
}
impl TextLayoutResult {
    pub fn translate_y(&mut self, dy: f32) {
        self.y += dy;
    }
}
#[derive(Debug, Deserialize, Clone)]
pub struct PdfTemplate {
    pub name: String,
    pub width: f32,
    pub height: f32,
    #[serde(rename = "backgroundImage")]
    pub background_image: Option<String>,
    /// Lề trang (px). Mẫu cũ không có thì dùng lề mặc định.
    #[serde(default)]
    pub margins: Option<PageMargins>,
    /// Có thì đây là mẫu tem nhãn.
    #[serde(default)]
    pub label: Option<crate::label::LabelConfig>,
    pub elements: Vec<Element>,
}

/// Lề trái, phải chỉ dùng khi thiết kế; khi in chỉ cần lề trên, dưới để sang trang.
#[derive(Debug, Deserialize, Clone, Copy, Default)]
pub struct PageMargins {
    #[serde(default)]
    pub top: Option<f32>,
    #[serde(default)]
    pub bottom: Option<f32>,
}

/// Lề trên, dưới đã kiểm tra. Cùng quy tắc với `resolveMargins` trong
/// pdf/margins.ts của ai-print-template-designer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlowMargins {
    pub top: f32,
    pub bottom: f32,
}

impl Default for FlowMargins {
    fn default() -> Self {
        use crate::pagination::constants::{DEFAULT_MARGIN_BOTTOM, DEFAULT_MARGIN_TOP};
        Self {
            top: DEFAULT_MARGIN_TOP,
            bottom: DEFAULT_MARGIN_BOTTOM,
        }
    }
}

impl PdfTemplate {
    pub fn flow_margins(&self) -> FlowMargins {
        let default = FlowMargins::default();
        let Some(m) = self.margins else {
            return default;
        };
        let pick = |v: Option<f32>, or: f32| v.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(or);
        let own = FlowMargins {
            top: pick(m.top, default.top),
            bottom: pick(m.bottom, default.bottom),
        };
        // Lề chiếm quá nửa trang thì không còn chỗ in nội dung.
        if own.top + own.bottom > self.height / 2.0 {
            default
        } else {
            own
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Page {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(tag = "type")]
pub enum Element {
    #[serde(rename = "text")]
    Text(TextElement),

    #[serde(rename = "table")]
    Table(TableElement),

    #[serde(rename = "line")]
    Line(LRCElement),

    #[serde(rename = "rect")]
    Rect(LRCElement),

    #[serde(rename = "circle")]
    Circle(LRCElement),

    #[serde(rename = "image", alias = "qrcode")]
    Image(LRCElement),

    #[serde(rename = "grid")]
    Grid(GridElement),
}

impl Element {
    pub fn visible_if(&self) -> Option<String> {
        match self {
            Element::Text(e) => e.visible_if.clone(),
            Element::Table(e) => e.visible_if.clone(),
            Element::Line(e) => e.visible_if.clone(),
            Element::Rect(e) => e.visible_if.clone(),
            Element::Circle(e) => e.visible_if.clone(),
            Element::Image(e) => e.visible_if.clone(),
            Element::Grid(e) => e.visible_if.clone(),
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            Element::Text(e) => e.name.as_deref(),
            Element::Table(e) => e.name.as_deref(),
            Element::Line(e) => e.name.as_deref(),
            Element::Rect(e) => e.name.as_deref(),
            Element::Circle(e) => e.name.as_deref(),
            Element::Image(e) => e.name.as_deref(),
            Element::Grid(e) => e.name.as_deref(),
        }
    }

    pub fn as_text(&self) -> Option<&TextElement> {
        match self {
            Element::Text(e) => Some(e),
            _ => None,
        }
    }

    pub fn x(&self) -> f32 {
        match self {
            Element::Text(e) => e.x,
            Element::Table(e) => e.x,
            Element::Line(e) => e.x,
            Element::Rect(e) => e.x,
            Element::Circle(e) => e.x,
            Element::Image(e) => e.x,
            Element::Grid(e) => e.x,
        }
    }

    pub fn y(&self) -> f32 {
        match self {
            Element::Text(e) => e.y,
            Element::Table(e) => e.y,
            Element::Line(e) => e.y,
            Element::Rect(e) => e.y,
            Element::Circle(e) => e.y,
            Element::Image(e) => e.y,
            Element::Grid(e) => e.y,
        }
    }

    pub fn height(&self) -> f32 {
        match self {
            Element::Text(e) => e.height,
            Element::Table(e) => e.height,
            Element::Line(e) => e.height,
            Element::Rect(e) => e.height,
            Element::Circle(e) => e.height,
            Element::Image(e) => e.height,
            Element::Grid(e) => e.height,
        }
    }
}

pub trait ElementVecExt {
    fn extract_page_number(self) -> (Option<Element>, Vec<Element>);
    fn sort_by_y(&mut self);
}

impl ElementVecExt for Vec<Element> {
    fn extract_page_number(self) -> (Option<Element>, Vec<Element>) {
        let mut page_number = None;

        let elements = self
            .into_iter()
            .filter_map(|e| {
                if e.name() == Some("pageNumber") {
                    page_number = Some(e);
                    None
                } else {
                    Some(e)
                }
            })
            .collect();

        (page_number, elements)
    }

    fn sort_by_y(&mut self) {
        self.sort_by(|a, b| a.y().total_cmp(&b.y()));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElementStyle {
    #[serde(default)]
    #[serde(rename = "backgroundColor")]
    pub background_color: Option<String>,

    #[serde(default)]
    pub opacity: Option<f32>,

    #[serde(default)]
    #[serde(rename = "fontSize")]
    pub font_size: Option<f32>,

    #[serde(default)]
    pub color: Option<String>,

    #[serde(default)]
    #[serde(rename = "textAlign")]
    pub text_align: Option<String>,

    /// Căn dọc: top / middle / bottom. Không khai báo: ô tiêu đề bảng căn giữa,
    /// còn lại căn trên.
    #[serde(default)]
    #[serde(rename = "verticalAlign")]
    pub vertical_align: Option<String>,

    #[serde(default)]
    #[serde(rename = "fontWeight")]
    pub font_weight: Option<String>,

    #[serde(default)]
    #[serde(rename = "fontStyle")]
    pub font_style: Option<String>,

    #[serde(default)]
    #[serde(rename = "textDecoration")]
    pub text_decoration: Option<String>,

    #[serde(default)]
    #[serde(rename = "borderColor")]
    pub border_color: Option<String>,

    #[serde(default)]
    #[serde(rename = "borderRadius")]
    pub border_radius: Option<f32>,

    #[serde(default)]
    #[serde(rename = "borderWidth")]
    pub border_width: Option<f32>,

    #[serde(default)]
    #[serde(rename = "borderStyle")]
    pub border_style: Option<String>,

    #[serde(default)]
    pub padding: Option<f32>,

    #[serde(default)]
    #[serde(rename = "fontFamily")]
    pub font_family: Option<String>,

    #[serde(default)]
    #[serde(rename = "marginTop")]
    pub margin_top: Option<f32>,

    #[serde(default)]
    #[serde(rename = "marginRight")]
    pub margin_right: Option<f32>,

    #[serde(default)]
    #[serde(rename = "marginBottom")]
    pub margin_bottom: Option<f32>,

    #[serde(default)]
    #[serde(rename = "marginLeft")]
    pub margin_left: Option<f32>,

    #[serde(rename = "fixPosition")]
    pub fix_position: Option<bool>,

    /// Các đối tượng cùng giá trị này được giữ trên một trang (khối chữ ký...).
    #[serde(default)]
    #[serde(rename = "keepGroup")]
    pub keep_group: Option<String>,

    /// Kiểu vẽ ô đánh dấu ☑/☐: "switch" là công tắc, không khai báo là ô vuông.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "markStyle")]
    pub mark_style: Option<String>,

    /// Màu ô đánh dấu khi bật và khi tắt, không khai báo thì theo màu chữ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "activeColor")]
    pub active_color: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "inactiveColor")]
    pub inactive_color: Option<String>,

    /// Viền riêng từng cạnh. Ở ô: viền của ô. Ở bảng, Grid: viền khung ngoài.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borders: Option<crate::edges::Borders>,
}

impl ElementStyle {
    pub fn fix_position(&self) -> bool {
        self.fix_position.unwrap_or(false)
    }
}
impl Default for ElementStyle {
    fn default() -> Self {
        Self {
            background_color: Some("transparent".to_string()),
            opacity: Some(1.0),
            font_size: None,
            color: Some("#000000".to_string()),
            text_align: Some("left".to_string()),
            vertical_align: None,
            font_weight: Some("normal".to_string()),
            font_style: Some("normal".to_string()),
            text_decoration: Some("none".to_string()),
            border_color: None,
            border_radius: None,
            border_width: None,
            border_style: None,
            padding: None,
            font_family: None,
            margin_top: None,
            margin_right: None,
            margin_left: None,
            margin_bottom: None,
            fix_position: None,
            keep_group: None,
            mark_style: None,
            active_color: None,
            inactive_color: None,
            borders: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct TextElement {
    pub x: f32,
    pub y: f32,

    pub width: f32,
    pub height: f32,

    pub content: String,
    pub name: Option<String>,

    #[serde(rename = "visibleIf")]
    pub visible_if: Option<String>,

    #[serde(rename = "fieldName")]
    pub field_name: Option<String>,

    #[serde(rename = "autoHeight")]
    pub auto_height: Option<bool>,

    #[serde(default)]
    pub style: Option<ElementStyle>,
}

impl TextElement {
    pub fn translate_y(&mut self, dy: f32) {
        self.y += dy;
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct LRCElement {
    pub name: Option<String>,
    pub x: f32,
    pub y: f32,

    #[serde(rename = "fieldName")]
    pub field_name: Option<String>,

    pub content: Option<String>,

    pub width: f32,
    pub height: f32,

    #[serde(rename = "visibleIf")]
    pub visible_if: Option<String>,

    #[serde(default)]
    pub style: Option<ElementStyle>,

    pub visible: Option<bool>,

    /// Có thì ảnh là QR hoặc mã vạch.
    #[serde(default)]
    pub barcode: Option<crate::barcode::Barcode>,
}
impl LRCElement {
    pub fn translate_y(&mut self, dy: f32) {
        self.y += dy;
    }
}
#[derive(Debug, Clone, Deserialize)]
pub struct GridElement {
    pub name: Option<String>,
    pub x: f32,
    pub y: f32,

    pub width: f32,
    pub height: f32,

    pub content: Option<String>,

    #[serde(rename = "fieldName")]
    pub field_name: Option<String>,

    #[serde(rename = "visibleIf")]
    pub visible_if: Option<String>,

    #[serde(default)]
    pub style: Option<ElementStyle>,

    /// {"columns":[{"width":"1fr"}],"rows":[{"height":"40px"}]}
    #[serde(default)]
    #[serde(rename = "gridConfig")]
    pub grid_config: Option<serde_json::Value>,

    /// Để dạng thô: kích thước của đối tượng con có thể là "auto", "100%".
    #[serde(default)]
    #[serde(rename = "childElements")]
    pub child_elements: Vec<serde_json::Value>,
}
