use pdf_core::{
    models::{Element, FlowMargins, PdfTemplate},
    pagination::{
        layout_builder::LayoutBuilder,
        paginator::{PageItem, Paginator},
        plan::{plan_pages, PlanItem, Slot},
    },
    renderer::render_bytes,
    table::table_row::TableRow,
    template::models::FormatterContext,
    utils::load_fonts,
};
use printpdf::PdfDocument;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    page_height: f32,
    continuous: bool,
    #[serde(default)]
    margins: Option<CaseMargins>,
    items: Vec<PlanItem>,
    slots: Vec<Vec<Slot>>,
}

#[derive(Deserialize)]
struct CaseMargins {
    top: f32,
    bottom: f32,
}

/// File này phải giống hệt pdf/plan.cases.json bên ai-print-template-designer.
#[test]
fn plan_matches_the_shared_cases() {
    let cases: Vec<Case> = serde_json::from_str(include_str!("fixtures/plan.cases.json")).unwrap();
    for c in cases {
        let margins = c.margins.map_or(FlowMargins::default(), |m| FlowMargins {
            top: m.top,
            bottom: m.bottom,
        });
        assert_eq!(
            plan_pages(&c.items, c.page_height, c.continuous, margins),
            c.slots,
            "{}",
            c.name
        );
    }
}

fn build(elements: Value, data: &Value) -> Vec<PageItem> {
    let mut pdf = PdfDocument::new("pagination test");
    let fonts = load_fonts(&mut pdf).unwrap();
    let elements: Vec<Element> = serde_json::from_value(elements).unwrap();
    elements
        .iter()
        .map(|e| LayoutBuilder::build_item(&fonts, 1123.0, e, data, &FormatterContext::default()))
        .collect()
}

fn texts(items: &[PageItem]) -> Vec<(String, f32, f32)> {
    items
        .iter()
        .filter_map(|i| match i {
            PageItem::Text { layout, .. } => Some((
                layout
                    .lines
                    .iter()
                    .flat_map(|l| &l.runs)
                    .map(|r| r.text.as_str())
                    .collect(),
                layout.x,
                layout.y,
            )),
            _ => None,
        })
        .collect()
}

fn child(row: usize, col: usize, content: &str) -> Value {
    json!({"type":"text", "name":"t", "content":content, "width":"100%", "height":"auto",
        "gridPosition":{"row":row, "col":col}, "style":{"fontSize":10}})
}

fn grid(children: Vec<Value>) -> Value {
    json!([{"type":"grid", "name":"g", "x":40, "y":100, "width":300, "height":80,
        "style":{"borderWidth":1, "borderColor":"#000000", "padding":4},
        "gridConfig":{"columns":[{"width":"100px"},{"width":"1fr"}],"rows":[{"height":"1fr"},{"height":"1fr"}]},
        "childElements":children}])
}

fn place(elements: Value, data: &Value) -> Vec<Vec<PageItem>> {
    let (pages, _) = Paginator::paginate(build(elements, data), 794.0, 1123.0, false, FlowMargins::default()).unwrap();
    pages.into_iter().map(|p| p.items).collect()
}

#[test]
fn grid_places_children_in_their_cells() {
    let pages = place(
        grid(vec![child(1, 1, "A"), child(1, 2, "B"), child(2, 2, "C")]),
        &json!({}),
    );
    let got = texts(&pages[0]);
    assert_eq!(got[0], ("A".into(), 44.0, 104.0));
    assert_eq!(got[1], ("B".into(), 144.0, 104.0));
    assert_eq!(got[2], ("C".into(), 144.0, 144.0));
}

#[test]
fn grid_accepts_zero_based_positions_and_binds_data() {
    let mut a = child(0, 0, "{value}");
    a["fieldName"] = json!("ten");
    let pages = place(grid(vec![a, child(1, 1, "D")]), &json!({"ten":"An"}));
    let got = texts(&pages[0]);
    assert_eq!(got[0], ("An".into(), 44.0, 104.0));
    assert_eq!(got[1], ("D".into(), 144.0, 144.0));
}

#[test]
fn long_text_grows_its_row_and_pushes_what_is_below() {
    let mut elements = grid(vec![child(1, 1, &"dài ".repeat(60)), child(2, 1, "X")]);
    elements.as_array_mut().unwrap().push(
        json!({"type":"text","name":"below","x":40,"y":190,"width":200,"height":20,"content":"SAU"}),
    );
    let pages = place(elements, &json!({}));
    let got = texts(&pages[0]);
    let (x, below) = (got[1].2, got[2].2);
    assert!(x > 160.0, "hàng 2 phải bị đẩy xuống: {x}");
    // Hàng 2 cao 40px, cách đáy Grid 10px như thiết kế.
    assert!((below - (x - 4.0 + 40.0 + 10.0)).abs() < 0.01);
}

#[test]
fn hidden_children_and_unsupported_children_are_skipped() {
    let mut hidden = child(1, 1, "ẨN");
    hidden["visibleIf"] = json!(r#"{"watch":["no"],"visible":"return !empty(no)"}"#);
    let table =
        json!({"type":"table","x":0,"y":0,"width":10,"height":10,"gridPosition":{"row":2,"col":1}});
    let pages = place(
        grid(vec![hidden, table, child(1, 1, "B")]),
        &json!({"no":""}),
    );
    let got = texts(&pages[0]);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].2, 104.0);
}

#[test]
fn a_grid_without_config_does_not_break_the_report() {
    let elements = json!([{"type":"grid","name":"g","x":0,"y":0,"width":100,"height":50}]);
    assert!(texts(&place(elements, &json!({})).concat()).is_empty());
}

fn tall_table() -> Value {
    let column = |id: &str| json!({"id":id,"header":id,"fieldName":id,"width":150});
    json!([{"type":"table","name":"t","x":40,"y":100,"width":300,"height":48,"fieldName":"items",
        "columns":[column("a"),column("b")]}])
}

#[test]
fn a_row_taller_than_a_page_is_split_without_losing_lines() {
    let data = json!({"items":[{"a":"dòng ".repeat(3000),"b":"ngắn"}]});
    let mut pdf = PdfDocument::new("tall row");
    let fonts = load_fonts(&mut pdf).unwrap();
    let ctx = FormatterContext::default();
    let PageItem::Table { layout, .. } = build(tall_table(), &data).remove(0) else {
        panic!("phải là bảng")
    };
    let full = layout.rows[0].height;
    let parts = TableRow::split_tall_rows(&fonts, 1123.0, layout.rows, 979.0, &ctx);
    assert!(parts.len() > 1);
    assert!(parts.iter().all(|p| p.height <= 979.0));
    let mut next = 0;
    for part in &parts {
        let (from, count) = part.cells[0].lines.unwrap();
        assert_eq!(from, next);
        next += count;
    }
    // Mỗi phần có 6px đệm riêng, còn lại đúng bằng tổng chiều cao các dòng chữ.
    let text: f32 = parts.iter().map(|p| p.height - 6.0).sum();
    assert!((text - (full - 6.0)).abs() < 0.1);
    assert_eq!(parts[1].cells[1].lines.unwrap().1, 0);
}

#[test]
fn reports_that_used_to_panic_now_render() {
    for data in [
        json!({"items":[{"a":"dòng ".repeat(3000),"b":"ngắn"}]}),
        json!({"items":[]}),
    ] {
        let doc: PdfTemplate = serde_json::from_value(
            json!({"name":"x","width":794,"height":1123,"elements":tall_table()}),
        )
        .unwrap();
        let bytes = render_bytes(vec![doc], vec![data], &mut |_| {}).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
    }
}

#[test]
fn margins_come_from_the_template() {
    let margins = |m: Value| {
        let mut json = json!({"name":"x","width":794,"height":1123,"elements":[]});
        if !m.is_null() {
            json["margins"] = m;
        }
        let doc: PdfTemplate = serde_json::from_value(json).unwrap();
        let m = doc.flow_margins();
        (m.top, m.bottom)
    };
    assert_eq!(margins(Value::Null), (48.0, 72.0));
    assert_eq!(
        margins(json!({"top":60,"right":40,"bottom":30,"left":40})),
        (60.0, 30.0)
    );
    assert_eq!(margins(json!({"top":null,"bottom":-5})), (48.0, 72.0));
    assert_eq!(margins(json!({"top":500,"bottom":500})), (48.0, 72.0));
}
