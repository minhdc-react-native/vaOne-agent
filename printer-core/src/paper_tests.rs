use super::*;
use lopdf::dictionary;

const A4: (f32, f32) = (595.0, 842.0);
const A5: (f32, f32) = (419.5, 595.3);

fn mm(v: f32) -> f32 {
    v * 72.0 / 25.4
}

fn paper((w, h): (f32, f32)) -> Paper {
    Paper::from_points(w, h)
}

/// PDF có MediaBox khai báo ở nút cha, từng trang bổ sung thuộc tính riêng.
fn pdf(parent_box: Vec<Object>, pages: Vec<Dictionary>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let kids: Vec<Object> = pages
        .into_iter()
        .map(|mut page| {
            page.set("Type", "Page");
            page.set("Parent", root);
            doc.add_object(page).into()
        })
        .collect();
    let count = kids.len() as i64;
    doc.objects.insert(
        root,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count, "MediaBox" => parent_box }
            .into(),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

fn rect(w: f32, h: f32) -> Vec<Object> {
    vec![0.into(), 0.into(), w.into(), h.into()]
}

#[test]
fn detects_standard_paper_and_orientation() {
    assert_eq!((paper(A4).name, paper(A4).landscape), (Some("A4"), false));
    let a5_landscape = paper((A5.1, A5.0));
    assert_eq!((a5_landscape.name, a5_landscape.landscape), (Some("A5"), true));
    assert_eq!(paper((612.0, 792.0)).name, Some("Letter"));
}

#[test]
fn roll_paper_is_custom_and_never_rotated() {
    let short = paper((mm(80.0), mm(60.0)));
    assert_eq!((short.name, short.landscape), (None, false));
    assert_eq!(short.media(), "Custom.80x60mm");
}

#[test]
fn reads_inherited_rotated_and_cropped_pages() {
    let bytes = pdf(
        rect(A4.0, A4.1),
        vec![
            dictionary! {},
            dictionary! { "Rotate" => 90 },
            dictionary! { "CropBox" => rect(A5.0, A5.1) },
            dictionary! { "MediaBox" => rect(mm(80.0), mm(200.0)) },
        ],
    );
    let found: Vec<_> = pdf_papers(&bytes)
        .unwrap()
        .into_iter()
        .map(|p| (p.media(), p.landscape))
        .collect();
    let expected = [("A4", false), ("A4", true), ("A5", false), ("Custom.80x200mm", false)];
    assert_eq!(found, expected.map(|(m, l)| (m.to_string(), l)));
    assert!(pdf_papers(b"not a pdf").is_err());
}

#[test]
fn one_paper_is_one_job_with_original_options() {
    let options = PrintOptions {
        copies: Some(3),
        page_ranges: Some("1-2".into()),
        ..Default::default()
    };
    let jobs = split_by_paper(&options, &[paper(A4), paper(A4), paper(A5)]).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].paper.as_deref(), Some("A4"));
    assert_eq!(jobs[0].copies, Some(3));
    assert_eq!(jobs[0].page_ranges.as_deref(), Some("1-2"));
}

#[test]
fn mixed_papers_are_split_and_collated() {
    let options = PrintOptions { copies: Some(2), ..Default::default() };
    let jobs = split_by_paper(&options, &[paper(A4), paper(A4), paper(A5)]).unwrap();
    let jobs: Vec<_> = jobs
        .iter()
        .map(|j| (j.paper.as_deref().unwrap(), j.page_ranges.as_deref().unwrap(), j.copies))
        .collect();
    let once = [("A4", "1,2", Some(1)), ("A5", "3", Some(1))];
    assert_eq!(jobs, [once, once].concat());
}

#[test]
fn page_range_outside_document_is_an_error() {
    let options = PrintOptions { page_ranges: Some("9".into()), ..Default::default() };
    assert!(split_by_paper(&options, &[paper(A4)]).is_err());
}

#[test]
fn page_keeps_real_size_unless_paper_is_smaller() {
    let area = PrintArea {
        dpi: (300, 300),
        physical: (2480, 3508),
        printable: (2380, 3408),
        offset: (50, 50),
    };
    assert_eq!(place_page((2480, 3508), &area), (-50, -50, 2480, 3508));
    assert_eq!(place_page((1748, 2480), &area), (-50, -50, 1748, 2480));
    // A3 trên giấy A4: thu nhỏ vừa vùng in được, giữ tỉ lệ.
    let (x, y, w, h) = place_page((3508, 4961), &area);
    assert_eq!((x, y), (0, 0));
    assert!(w <= 2380 && h <= 3408 && (w == 2380 || h == 3408));
}
