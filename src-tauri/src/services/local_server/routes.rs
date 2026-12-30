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
                || TRAY_ORIGINS.contains(&origin.as_str()) =>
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
