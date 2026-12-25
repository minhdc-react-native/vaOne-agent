use super::{handlers, print};
use crate::services::{web_sync, ws};
use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post},
    Router,
};
use tower_http::cors::CorsLayer;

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
        .layer(CorsLayer::permissive())
        .layer(DefaultBodyLimit::max(100 * 1024 * 1024)) // 100MB
}
