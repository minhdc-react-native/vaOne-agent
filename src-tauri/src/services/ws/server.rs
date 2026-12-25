use axum::{
    extract::{ws::WebSocketUpgrade, State},
    http::{header::ORIGIN, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};

use crate::services::ws::handler::handle_socket;
use crate::state::WsState;

/// Trang web gửi yêu cầu. Trình duyệt tự điền Origin, trang không sửa được;
/// "null" là khung bị cô lập, không xác định được trang nào.
pub fn request_origin(headers: &HeaderMap) -> Option<String> {
    let origin = headers.get(ORIGIN)?.to_str().ok()?;
    (origin != "null").then(|| origin.to_string())
}

pub async fn ws_handler(
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    State(state): State<WsState>,
) -> Response {
    let Some(origin) = request_origin(&headers) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    ws.on_upgrade(|socket| handle_socket(socket, state, origin))
}
