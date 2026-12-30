use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;

use crate::services::web_sync::origin_revoked;
use crate::state::{WsClient, WsState};

pub async fn handle_socket(socket: WebSocket, state: WsState, origin: String) {
    let (mut sender, mut receiver) = socket.split();

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    state.add_client(WsClient {
        origin: origin.clone(),
        tx,
    });

    // Task gửi dữ liệu từ server -> client
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    // Task nhận dữ liệu từ client (nếu sau này cần)
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(text) => {
                    println!("Receive: {}", text);
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    // Một bên kết thúc thì hủy bên còn lại. Trước đây dùng join!: client đóng
    // kết nối nhưng send_task vẫn sống tới lần broadcast kế tiếp.
    // Hủy send_task sẽ drop rx -> tx trong danh sách client gửi lỗi và bị loại.
    let mut send_task = send_task;
    let mut recv_task = recv_task;
    tokio::select! {
        _ = &mut send_task => recv_task.abort(),
        _ = &mut recv_task => send_task.abort(),
        _ = origin_revoked(&origin) => {
            send_task.abort();
            recv_task.abort();
        }
    }

    println!("WebSocket disconnected");
}
