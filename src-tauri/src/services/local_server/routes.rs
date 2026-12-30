use super::{handlers, print};
use crate::services::{web_sync, ws, ws::server::request_origin};
use axum::{
    extract::{DefaultBodyLimit, Request},
    http::StatusCode,
    middleware::{from_fn, Next},
    response::Response,
    routing::{get, post},
    Router,
};
use tower_http::cors::CorsLayer;

/// Giao diện của chính plugin: macOS/Linux và Windows.
const TRAY_ORIGINS: &[&str] = &["tauri://localhost", "http://tauri.localhost"];

/// Các đường phục vụ in: trang web cài riêng đã khai báo gọi được dù chưa có tài khoản.
/// Không thêm đường nào đọc hóa đơn, token hay điều khiển plugin vào đây.
///
/// `/ws` có trong này vì web chỉ cho in khi nối được `/ws`. Trang không có tài khoản
/// không nộp được token (`/sync_token`) nên không nhận sự kiện nào qua đó.
const PRINT_PATHS: &[&str] = &[
    "/ping",
    "/ws",
    "/get_printer",
    "/render_pdf",
    "/pdf_info",
    "/print_pdf",
    "/open_drawer",
];

pub fn router() -> Router {
    Router::new()
        .route("/ping", get(handlers::ping))
        .route("/sync_token", post(handlers::sync_token))
        .route("/message", post(handlers::message))
        .route("/open_tray_page", post(handlers::open_tray_page))
        .route("/get_printer", get(handlers::get_printers))
        .route("/render_pdf", post(handlers::render_pdf))
        .merge(print::router())
        .route("/exit", post(handlers::exit_app))
        .merge(ws::router::router())
        .merge(web_sync::router())
        // Bọc mọi đường ở trên, kể cả đường thêm sau này. Nằm trong CORS để
        // trình duyệt vẫn hỏi trước (preflight) được.
        .layer(from_fn(require_known_origin))
        .layer(CorsLayer::permissive())
        .layer(DefaultBodyLimit::max(100 * 1024 * 1024)) // 100MB
}

/// Chỉ trang web của mình và giao diện plugin được gọi: server nghe trên máy
/// người dùng nên trang nào mở trong trình duyệt cũng gọi tới được.
async fn require_known_origin(request: Request, next: Next) -> Result<Response, StatusCode> {
    match request_origin(request.headers()) {
        Some(origin)
            if web_sync::origin_allowed(&origin)
                || TRAY_ORIGINS.contains(&origin.as_str())
                || (PRINT_PATHS.contains(&request.uri().path())
                    && web_sync::print_allowed(&origin)) =>
        {
            Ok(next.run(request).await)
        }
        _ => Err(StatusCode::FORBIDDEN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::Method;

    /// Không gọi /exit, /message... bằng origin hợp lệ để test không có tác dụng phụ.
    #[tokio::test]
    async fn declared_page_without_account_only_prints() {
        crate::state::init_ws_state();
        let dir = std::env::temp_dir().join(format!("vaone-print-{}", uuid::Uuid::new_v4()));
        let db = vaone_tax_sync::database::Database::new(dir.join("test.sqlite3")).unwrap();
        let origin = "http://10.1.2.3:8090";
        db.save_web_origin("http://10.1.2.3:30333", origin).unwrap();
        let _guard = web_sync::lock_origins_for_test();
        web_sync::reload_custom_origins(&db);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router()).await });
        let status = |method: Method, path: &str| {
            let request = reqwest::Client::new()
                .request(method, format!("{base}{path}"))
                .header("origin", origin)
                .send();
            async move { request.await.unwrap().status().as_u16() }
        };

        assert_eq!(status(Method::GET, "/ping").await, 200);
        // Body rỗng nên không in gì; chỉ cần qua được bước kiểm tra trang web.
        for path in ["/render_pdf", "/pdf_info"] {
            assert_ne!(status(Method::POST, path).await, 403, "{path}");
        }
        assert_ne!(status(Method::GET, "/ws").await, 403);
        assert_eq!(status(Method::GET, "/web-sync").await, 403);
        for path in ["/sync_token", "/message", "/open_tray_page", "/exit"] {
            assert_eq!(status(Method::POST, path).await, 403, "{path}");
        }
        server.abort();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn every_route_rejects_unknown_pages() {
        crate::state::init_ws_state();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router()).await });
        let send = |method: Method, path: &str, origin: Option<&str>| {
            let mut request = reqwest::Client::new().request(method, format!("{base}{path}"));
            if let Some(origin) = origin {
                request = request.header("origin", origin);
            }
            request.send()
        };

        for (method, path) in [
            (Method::GET, "/ping"),
            (Method::GET, "/get_printer"),
            (Method::GET, "/ws"),
            (Method::GET, "/web-sync"),
            (Method::POST, "/sync_token"),
            (Method::POST, "/message"),
            (Method::POST, "/open_tray_page"),
            (Method::POST, "/render_pdf"),
            (Method::POST, "/pdf_info"),
            (Method::POST, "/print_pdf"),
            (Method::POST, "/open_drawer"),
            (Method::POST, "/exit"),
        ] {
            for origin in [
                None,
                Some("null"),
                Some("https://evil.com"),
                Some("https://web.vashop.vn.evil.com"),
                Some("http://tauri.localhost.evil.com"),
            ] {
                let reply = send(method.clone(), path, origin).await.unwrap();
                assert_eq!(reply.status(), 403, "{path} {origin:?}");
            }
        }

        for origin in ["https://web.vashop.vn", TRAY_ORIGINS[0], TRAY_ORIGINS[1]] {
            let reply = send(Method::GET, "/ping", Some(origin)).await.unwrap();
            assert_eq!(reply.status(), 200, "{origin}");
        }
        // Web dựa vào 404 để biết plugin là bản cũ.
        let reply = send(Method::GET, "/chua-co", Some("https://web.vashop.vn")).await;
        assert_eq!(reply.unwrap().status(), 404);
        server.abort();
    }
}
