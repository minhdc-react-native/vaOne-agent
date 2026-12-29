//! Các ca dùng chung với ai-print-template-designer (`pdf/*.cases.json`), hai bên phải cho cùng kết quả.
use pdf_core::{
    barcode,
    edges::{join, resolve, Borders, EdgeCell, Stroke},
    template::{expr::Scope, models::FormatterContext},
};
use serde_json::{json, Value};

fn cases(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn expressions() {
    let file = cases(include_str!("fixtures/expr.cases.json"));
    let data = &file["data"];
    let mut wrong = Vec::new();
    for c in file["cases"].as_array().unwrap() {
        let scope = Scope::new(data, &FormatterContext::default()).with_value(c["value"].as_str());
        let content = c["content"].as_str().unwrap();
        let row = c["row"].as_u64().map(|i| (&data["ct"][i as usize], i as usize));
        let out = if c["mode"] == "cell" {
            scope.expand_cell(content, row, |t, _| t.to_string())
        } else {
            scope.expand_text(content)
        };
        if out != c["out"].as_str().unwrap() {
            wrong.push(format!("{content} (dòng {}): được {out:?}, cần {}", c["row"], c["out"]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn borders() {
    let stroke = |v: &Value| Stroke {
        width: v["width"].as_f64().unwrap() as f32,
        style: v["style"].as_str().unwrap().into(),
        color: v["color"].as_str().unwrap().into(),
    };
    for c in cases(include_str!("fixtures/edges.cases.json")).as_array().unwrap() {
        let borders = |v: &Value| -> Option<Borders> { serde_json::from_value(v.clone()).unwrap() };
        let own: Vec<_> = c["cells"].as_array().unwrap().iter().map(|v| (v, borders(&v["borders"]))).collect();
        let cells: Vec<EdgeCell> = own
            .iter()
            .map(|(v, b)| {
                let at = |k: &str| v[k].as_i64().unwrap() as i32;
                EdgeCell { x1: at("x1"), y1: at("y1"), x2: at("x2"), y2: at("y2"), borders: b.as_ref() }
            })
            .collect();
        let out: Vec<Value> = join(resolve(&cells, &stroke(&c["base"]), borders(&c["outer"]).as_ref()))
            .into_iter()
            .map(|s| json!([s.vertical, s.at, s.from, s.to, s.stroke.width as f64, s.stroke.style, s.stroke.color]))
            .collect();
        let expected: Vec<Value> = c["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                let k = &s["stroke"];
                json!([s["vertical"], s["at"], s["from"], s["to"], k["width"].as_f64(), k["style"], k["color"]])
            })
            .collect();
        assert_eq!(out, expected, "{}", c["name"]);
    }
}

#[test]
fn barcodes() {
    for c in cases(include_str!("fixtures/barcode.cases.json")).as_array().unwrap() {
        let (kind, value) = (c["kind"].as_str().unwrap(), c["value"].as_str().unwrap());
        let rows = barcode::encode(kind, value).map(|m| {
            m.iter().map(|r| r.iter().map(|b| if *b { '1' } else { '0' }).collect::<String>()).collect::<Vec<_>>()
        });
        assert_eq!(json!(rows), c["rows"], "{kind} {value}");
    }
}
