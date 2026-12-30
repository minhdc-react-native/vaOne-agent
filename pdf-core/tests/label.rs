use lopdf::Document;
use pdf_core::{label, models::PdfTemplate, renderer::render_bytes};
use serde_json::{json, Value};

/// Phải giống hệt pdf/label.cases.json bên ai-print-template-designer.
#[test]
fn shared_cases() {
    let f: Value = serde_json::from_str(include_str!("fixtures/label.cases.json")).unwrap();
    for c in f["cases"].as_array().unwrap() {
        let config: label::LabelConfig = serde_json::from_value(c["label"].clone()).unwrap();
        let out: Vec<Value> = label::records(&config, f["record"].clone())
            .into_iter()
            .map(|(d, n)| {
                assert_eq!(d["phieu"], "PN1");
                json!([d["ten"], n])
            })
            .collect();
        assert_eq!(json!(out), c["out"], "{}", c["name"]);
        let s = label::sheet(&config, c["width"].as_f64().unwrap() as f32);
        assert_eq!(json!([s.columns, s.width as i64]), c["sheet"], "{}", c["name"]);
    }
}

fn template(label: Value) -> PdfTemplate {
    serde_json::from_value(json!({"name":"tem","width":132.28,"height":83.15,"label":label,"elements":[
        {"id":"a","name":"text_a","type":"text","x":6,"y":6,"width":120,"height":15,"fieldName":"ten","content":"{value}","style":{"fontSize":8}},
        {"id":"b","type":"image","x":6,"y":22,"width":120,"height":34,"content":"","barcode":{"kind":"code128","value":"{ma}"},"style":{}}
    ]})).unwrap()
}

/// Kích thước từng trang, mm.
fn sizes(docs: Vec<PdfTemplate>, datas: Vec<Value>) -> Vec<(i64, i64)> {
    let bytes = render_bytes(docs, datas, &mut |_| {}).unwrap();
    let pdf = Document::load_mem(&bytes).unwrap();
    pdf.get_pages()
        .values()
        .map(|id| {
            let b = pdf.get_dictionary(*id).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
            let mm = |i: usize| (b[i].as_float().unwrap() * 25.4 / 72.0).round() as i64;
            (mm(2), mm(3))
        })
        .collect()
}

#[test]
fn page_is_exactly_one_label_row() {
    let data = json!({"ct":[{"ten":"A","ma":"1","sl":2},{"ten":"B","ma":"2","sl":3}]});
    let three = json!({"columns":3,"gapX":7.56,"source":"ct","quantity":"sl"});
    // 5 tem, 3 tem một hàng: hai hàng rộng 3 x 35 + 2 x 2 mm.
    assert_eq!(sizes(vec![template(three.clone())], vec![data.clone()]), vec![(109, 22); 2]);
    // Tem của phiếu sau nối tiếp trên hàng còn trống.
    assert_eq!(sizes(vec![template(three)], vec![data.clone(), data.clone()]).len(), 4);
    assert_eq!(sizes(vec![template(json!({"columns":1,"source":"ct","quantity":"sl"}))], vec![data]), vec![(35, 22); 5]);
    // Tem trống vẫn đúng cỡ.
    let mut empty = template(json!({"columns":1}));
    empty.elements.clear();
    assert_eq!(sizes(vec![empty], vec![json!({})]), vec![(35, 22)]);
}

#[test]
fn reports_and_labels_can_be_mixed() {
    let a4: PdfTemplate = serde_json::from_value(json!({"name":"x","width":794,"height":1123,"elements":[{"id":"r","type":"rect","x":50,"y":60,"width":10,"height":10,"style":{}}]})).unwrap();
    let tag = template(json!({"columns":2}));
    let out = sizes(vec![tag.clone(), a4, tag], vec![json!({"ma":"1"}); 3]);
    assert_eq!(out, vec![(70, 22), (210, 297), (70, 22)]);
}

#[test]
fn nothing_or_too_many_labels_is_an_error() {
    for sl in [0, 1_000_000] {
        let doc = template(json!({"columns":1,"quantity":"sl"}));
        assert!(render_bytes(vec![doc], vec![json!({"sl":sl})], &mut |_| {}).is_err(), "{sl}");
    }
}
