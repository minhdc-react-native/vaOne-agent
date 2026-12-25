use std::sync::{Mutex, OnceLock};

use reqwest::{cookie::Jar, Client};
use tauri::{menu::MenuItem, AppHandle, Wry};

pub static CURRENT_ROUTE: OnceLock<Mutex<String>> = OnceLock::new();

pub static MAIN_READY: AtomicBool = AtomicBool::new(false);

// ==========================
// APP HANDLE (Tauri)
// ==========================
pub static APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

// ==========================
// APP STATE (BUSINESS STATE)
// ==========================
pub static APP_STATE: OnceLock<Mutex<AppState>> = OnceLock::new();

/// Dòng menu khay đếm số web app đang kết nối.
pub static WEB_APPS_MENU: OnceLock<MenuItem<Wry>> = OnceLock::new();

static COOKIE_JAR: OnceLock<Arc<Jar>> = OnceLock::new();
static HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

pub fn get_cookie_jar() -> &'static Arc<Jar> {
    COOKIE_JAR.get_or_init(|| Arc::new(Jar::default()))
}

pub fn get_client() -> &'static Client {
    HTTP_CLIENT.get_or_init(|| {
        // Có timeout để server treo không làm treo cả tiến trình đồng bộ.
        // read_timeout tính theo từng lần đọc nên không ảnh hưởng tải file lớn.
        Client::builder()
            .cookie_provider(get_cookie_jar().clone())
            .connect_timeout(std::time::Duration::from_secs(15))
            .read_timeout(std::time::Duration::from_secs(120))
            .build()
            .expect("Không tạo được HTTP client")
    })
}

// ==========================
// UPDATE SYNC STATE
// ==========================
pub fn update_sync<F>(tenant_id: &str, f: F)
where
    F: FnOnce(&mut SyncState),
{
    if let Some(state) = APP_STATE.get() {
        let mut state = state.lock().unwrap();

        let tenant = state.tenants.entry(tenant_id.to_string()).or_default();

        f(&mut tenant.sync);
    }
}

pub fn try_start_sync(tenant_id: &str, source: &str) -> bool {
    let mut state = APP_STATE
        .get()
        .expect("APP_STATE not initialized")
        .lock()
        .unwrap();

    let tenant = state.tenants.entry(tenant_id.to_string()).or_default();

    if tenant.sync.running {
        return false;
    }

    tenant.sync.running = true;
    tenant.sync.source = source.to_string();
    tenant.sync.completed = 0;
    tenant.sync.failed = 0;
    tenant.sync.success = 0;
    tenant.sync.total = None;
    tenant.sync.current_invoice = None;
    tenant.sync.message.clear();
    tenant.sync.is_error_api = false;

    if let Some(ws) = WS_STATE.get() {
        ws.send_to_owner(tenant.origin.as_deref(), "SYNC_STATE", tenant_id, &tenant.sync);
    }

    true
}

// ==========================
// GET SYNC STATE
// ==========================
pub fn get_sync(tenant_id: &str) -> Option<SyncState> {
    APP_STATE
        .get()
        .expect("APP_STATE not initialized")
        .lock()
        .unwrap()
        .tenants
        .get(tenant_id)
        .map(|t| t.sync.clone())
}

// ======================================================
// WEBSOCKET STATE (TRAY → WEB REALTIME LAYER)
// ======================================================

use std::sync::Arc;
use tokio::sync::mpsc;

/// Một trang web đang nối vào /ws, kèm origin do trình duyệt khai báo.
pub struct WsClient {
    pub origin: String,
    pub tx: mpsc::UnboundedSender<String>,
}

// ==========================
// GLOBAL WS STATE
// ==========================
pub static WS_STATE: OnceLock<WsState> = OnceLock::new();

// ==========================
// INIT WS STATE (CALL IN MAIN)
// ==========================
pub fn init_ws_state() {
    let state = WsState {
        clients: Arc::new(Mutex::new(Vec::new())),
    };

    let _ = WS_STATE.set(state);
}

// ==========================
// WS STATE IMPLEMENTATION
// ==========================
#[derive(Clone)]
pub struct WsState {
    clients: Arc<Mutex<Vec<WsClient>>>,
}

impl WsState {
    /// thêm client khi connect
    pub fn add_client(&self, client: WsClient) {
        self.clients.lock().unwrap().push(client);
    }

    /// Gửi sự kiện của một tenant tới đúng trang web đã nộp token cho tenant đó.
    /// Trang nào mở trên máy cũng nối vào /ws được, nên không gửi cho tất cả.
    pub fn send_to_owner<T: serde::Serialize>(
        &self,
        owner: Option<&str>,
        event: &str,
        tenant_id: &str,
        data: T,
    ) {
        let message = serde_json::json!({
            "event": event,
            "tenantId": tenant_id,
            "data": data
        })
        .to_string();

        // Gửi lỗi nghĩa là client đã ngắt: loại khỏi danh sách.
        self.clients.lock().unwrap().retain(|client| {
            if owner == Some(client.origin.as_str()) {
                client.tx.send(message.clone()).is_ok()
            } else {
                !client.tx.is_closed()
            }
        });
    }
}

/// Gửi sự kiện khi chưa giữ khóa APP_STATE.
pub fn emit_tenant_event<T: serde::Serialize>(event: &str, tenant_id: &str, data: T) {
    let owner = APP_STATE.get().and_then(|state| {
        let state = state.lock().unwrap();
        state.tenants.get(tenant_id)?.origin.clone()
    });
    if let Some(ws) = WS_STATE.get() {
        ws.send_to_owner(owner.as_deref(), event, tenant_id, data);
    }
}

// ==========================
// HELPER: EMIT SYNC STATE
// ==========================
pub fn emit_sync_state(tenant_id: &str) {
    if let Some(sync) = get_sync(tenant_id) {
        emit_tenant_event("SYNC_STATE", tenant_id, &sync);
    }
}
// ==========================
// UPDATE SYNC + EMIT
// ==========================
pub fn update_sync_emit<F>(tenant_id: &str, f: F)
where
    F: FnOnce(&mut SyncState),
{
    if let Some(state) = APP_STATE.get() {
        let mut state = state.lock().unwrap();

        let tenant = state.tenants.entry(tenant_id.to_string()).or_default();

        f(&mut tenant.sync);

        if let Some(ws) = WS_STATE.get() {
            ws.send_to_owner(tenant.origin.as_deref(), "SYNC_STATE", tenant_id, &tenant.sync);
        }
    }
}
use std::sync::atomic::AtomicBool;

use crate::models::system::{AppState, SyncState};
static SYNC_CANCEL: OnceLock<Arc<AtomicBool>> = OnceLock::new();

pub fn get_cancel_flag() -> Arc<AtomicBool> {
    SYNC_CANCEL
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_reach_only_the_page_that_owns_the_tenant() {
        let ws = WsState {
            clients: Default::default(),
        };
        let connect = |origin: &str| {
            let (tx, rx) = mpsc::unbounded_channel();
            ws.add_client(WsClient {
                origin: origin.into(),
                tx,
            });
            rx
        };
        let mut owner = connect("https://app.example");
        let mut other = connect("https://evil.example");

        ws.send_to_owner(Some("https://app.example"), "TOKEN_UPDATED", "t", "secret");
        assert!(owner.try_recv().unwrap().contains("secret"));
        assert!(other.try_recv().is_err());

        // Chưa trang nào nộp token: không gửi cho ai.
        ws.send_to_owner(None, "SYNC_STATE", "t", 1);
        assert!(owner.try_recv().is_err() && other.try_recv().is_err());

        drop(other);
        ws.send_to_owner(None, "SYNC_STATE", "t", 1);
        assert_eq!(ws.clients.lock().unwrap().len(), 1);
    }
}
