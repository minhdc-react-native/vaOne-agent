//! In file PDF mà trang web đang hiển thị (màn hình "Xem trước bản in").
//!
//! Web gửi nguyên file PDF trong body. `/pdf_info` trả về khổ giấy nhận diện
//! được để hiển thị, `/print_pdf` in ra máy in với khổ giấy lấy từ chính PDF.

use std::path::PathBuf;
use std::sync::LazyLock;

use axum::{
    body::Bytes,
    extract::Query,
    http::StatusCode,
    routing::post,
    Json, Router,
};
use printer_core::{Paper, PrintOptions, AUTO_PAPER};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::print_jobs::PrintJobs;
use crate::models::system::PrintResponse;

const MAX_COPIES: u32 = 99;

type ApiResult<T> = Result<Json<T>, (StatusCode, String)>;

pub fn router() -> Router {
    Router::new()
        .route("/pdf_info", post(pdf_info))
        .route("/print_pdf", post(print_pdf))
        .route("/open_drawer", post(open_drawer))
}

#[derive(Serialize)]
struct PdfInfo {
    pages: usize,
    /// Các khổ giấy khác nhau, theo thứ tự xuất hiện.
    papers: Vec<Paper>,
}

async fn pdf_info(pdf: Bytes) -> ApiResult<PdfInfo> {
    let pages = blocking(move || printer_core::pdf_papers(&pdf))
        .await?
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;

    let mut papers: Vec<Paper> = Vec::new();
    for paper in &pages {
        if !papers.contains(paper) {
            papers.push(paper.clone());
        }
    }
    Ok(Json(PdfInfo {
        pages: pages.len(),
        papers,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrintQuery {
    printer: Option<String>,
    copies: Option<u32>,
    duplex: Option<bool>,
    page_ranges: Option<String>,
    /// Mã lệnh in do web đặt, để gửi lại không bị in trùng.
    job_id: Option<String>,
    /// In bằng lệnh ESC/POS (máy in nhiệt): số điểm ngang của đầu in.
    escpos_dots: Option<u32>,
    /// Cắt giấy sau mỗi trang, chỉ dùng cùng `escpos_dots`.
    cut: Option<bool>,
}

impl PrintQuery {
    fn into_options(self) -> PrintOptions {
        let filled = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
        PrintOptions {
            printer: filled(self.printer),
            copies: Some(self.copies.unwrap_or(1).clamp(1, MAX_COPIES)),
            duplex: self.duplex,
            page_ranges: filled(self.page_ranges),
            paper: Some(AUTO_PAPER.into()),
            ..Default::default()
        }
    }
}

async fn print_pdf(Query(mut query): Query<PrintQuery>, pdf: Bytes) -> Json<PrintResponse> {
    static JOBS: LazyLock<PrintJobs> = LazyLock::new(Default::default);

    let job_id = query.job_id.take().filter(|id| !id.is_empty());
    let print = async move {
        blocking(move || print_now(query, &pdf))
            .await
            .unwrap_or_else(|(_, message)| Err(message))
    };
    // Chạy tách khỏi kết nối: web đóng giữa chừng thì vẫn ghi nhận được là đã in.
    let result = tokio::spawn(async move {
        match job_id {
            Some(id) => JOBS.run_once(&id, print).await,
            None => print.await,
        }
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()));

    respond(result)
}

/// `Ok(false)`: lệnh đang chờ trong hàng đợi vì chưa thấy máy in.
fn print_now(query: PrintQuery, pdf: &[u8]) -> Result<bool, String> {
    let escpos = query.escpos_dots.map(|dots| (dots, query.cut.unwrap_or(false)));
    let options = query.into_options();
    let printer = options.printer.clone();
    match escpos {
        Some((dots, cut)) => printer_core::print_escpos(&options, pdf, dots, cut),
        None => {
            printer_core::pdf_papers(pdf).map_err(|e| e.to_string())?;
            let file = TempPdf::write(pdf).map_err(|e| e.to_string())?;
            printer_core::print_pdf(options, &file.0.to_string_lossy()).map(|_| ())
        }
    }
    .map_err(|e| e.to_string())?;
    Ok(printer_core::wait_until_connected(printer.as_deref()))
}

#[derive(Deserialize)]
struct DrawerQuery {
    printer: Option<String>,
}

async fn open_drawer(Query(query): Query<DrawerQuery>) -> Json<PrintResponse> {
    let result = blocking(move || {
        let printer = query.printer.filter(|p| !p.trim().is_empty());
        printer_core::open_drawer(printer.as_deref()).map_err(|e| e.to_string())
    })
    .await
    .unwrap_or_else(|(_, message)| Err(message));
    respond(result.map(|_| true))
}

fn respond(result: Result<bool, String>) -> Json<PrintResponse> {
    Json(PrintResponse {
        success: result.is_ok(),
        // success + chưa printed: lệnh đang chờ trong hàng đợi vì chưa thấy máy in
        printed: result == Ok(true),
        message: result.err(),
    })
}

/// Đọc PDF và in mất tới vài giây: chạy ngoài thread của tokio.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, (StatusCode, String)> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// File tạm, tự xóa khi in xong hoặc khi có lỗi.
struct TempPdf(PathBuf);

impl TempPdf {
    fn write(pdf: &[u8]) -> std::io::Result<Self> {
        let file = Self(std::env::temp_dir().join(format!("{}.pdf", Uuid::new_v4())));
        std::fs::write(&file.0, pdf)?;
        Ok(file)
    }
}

impl Drop for TempPdf {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chỉ thử các đường không tới máy in thật.
    #[tokio::test]
    async fn checks_origin_and_pdf() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        crate::state::init_ws_state();
        let app = crate::services::local_server::routes::router();
        let server = tokio::spawn(async move { axum::serve(listener, app).await });
        let post = |path: &str, origin: Option<&str>| {
            let mut request = reqwest::Client::new()
                .post(format!("{base}{path}"))
                .body("not a pdf");
            if let Some(origin) = origin {
                request = request.header("origin", origin);
            }
            request.send()
        };
        let web = Some("https://web.vashop.vn");

        for path in ["/pdf_info", "/print_pdf"] {
            assert_eq!(post(path, None).await.unwrap().status(), 403);
            assert_eq!(post(path, Some("https://evil.com")).await.unwrap().status(), 403);
        }

        // Trình duyệt hỏi trước khi gửi PDF, chưa kèm nội dung.
        let preflight = reqwest::Client::new()
            .request(reqwest::Method::OPTIONS, format!("{base}/print_pdf"))
            .header("origin", web.unwrap())
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", "content-type")
            .send()
            .await
            .unwrap();
        assert!(preflight.status().is_success());
        assert_eq!(preflight.headers()["access-control-allow-headers"], "*");

        assert_eq!(post("/pdf_info", web).await.unwrap().status(), 400);
        let path = "/print_pdf?printer=A%20B&copies=2&duplex=true&pageRanges=1-2";
        let reply = post(path, web).await.unwrap();
        assert_eq!(reply.headers()["access-control-allow-origin"], "*");
        let reply: serde_json::Value = reply.json().await.unwrap();
        assert_eq!(reply["success"], false);
        assert!(reply["message"].as_str().unwrap().contains("PDF"));
        let reply = post("/print_pdf?escposDots=576&cut=true&jobId=x", web).await.unwrap();
        let reply: serde_json::Value = reply.json().await.unwrap();
        assert!(reply["message"].as_str().unwrap().contains("PDF"));
        server.abort();
    }

    #[test]
    fn options_always_use_paper_of_the_pdf() {
        let options = PrintQuery {
            printer: Some(" ".into()),
            copies: Some(0),
            duplex: Some(true),
            page_ranges: Some("1-2".into()),
            job_id: None,
            escpos_dots: None,
            cut: None,
        }
        .into_options();
        assert_eq!(options.paper.as_deref(), Some(AUTO_PAPER));
        assert_eq!((options.printer, options.copies), (None, Some(1)));
        assert_eq!(options.page_ranges.as_deref(), Some("1-2"));
    }
}
