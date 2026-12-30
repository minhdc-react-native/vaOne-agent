//! Kết nối với trang web vaShop, vaOne mở trên cùng máy (ws://127.0.0.1:15682/web-sync).
//!
//! Web gửi `{ id, type, data }`, nhận `{ type: "reply", id, ok, data | error }`.
//! Tin đầu tiên phải là `hello` kèm mã số thuế; kết nối chỉ đọc được dữ liệu
//! của mã số thuế đó. Tray chủ động gửi `statsChanged` khi số liệu đổi và
//! `saveInvoices` khi cần web lưu hóa đơn; web trả lời bằng `saveResult`.
//! `receiveSupplier` nhận hóa đơn từ nhà cung cấp, tiến độ báo bằng `supplierSync`;
//! `loginSupplier` chỉ đăng nhập, `logoutSupplier` đăng xuất, tài khoản đang đăng nhập báo bằng `supplierSession`.
//! `activity` kèm các tác vụ đang chạy được gửi khi vừa kết nối và mỗi khi đổi.

pub mod hub;
#[cfg(test)]
mod tests;

use std::sync::{Arc, LazyLock, Mutex, RwLock};

use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    http::{header::ORIGIN, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;
use vaone_tax_sync::{
    database::Database,
    db::invoice_database::{InvoiceDatabase, InvoiceDatabaseManager},
    models::{InvoiceCounts, InvoiceKey, TaskProgress, TaxAccount, UnsyncedFilter},
    worker::upload_payload,
};

use crate::commands::system::run_blocking;
use crate::services::other_invoice::web_receive;
use crate::services::progress_store::ProgressStore;
use crate::services::worker_manage::TaxSyncWorkerManager;
use crate::state::{APP_HANDLE, WEB_APPS_MENU};
use crate::utils::public::navigate_to_route;
use hub::{is_target_store, web_can_sync, WebSyncHub};

/// Các trang web được phép đọc hóa đơn. Mọi trang khác bị từ chối vì server
/// này nghe trên máy người dùng, trang nào mở trong trình duyệt cũng gọi được.
const WEB_ORIGINS: &[&str] = &["https://web.vashop.vn", "https://web.vaone.vn"];

/// Trang web dev, chỉ bản debug của tray cho phép: http không mã hóa nên có thể
/// bị chèn mã trên đường truyền, không được mở cho máy khách hàng.
const DEV_WEB_ORIGINS: &[&str] = &["http://118.71.49.147:8089"];

/// Trang web `http://` cài riêng mà người dùng tự khai báo trong tài khoản,
/// cho phép ở mọi bản. Hết tài khoản dùng đường dẫn API đó thì tự bỏ.
static CUSTOM_ORIGINS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Mọi trang web cài riêng đã khai báo: chỉ được in, không cần tài khoản.
static PRINT_ORIGINS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Đọc lại các trang web cài riêng: khi khởi động và khi tài khoản đổi.
pub fn reload_custom_origins(db: &Database) {
    // Không đọc được thì không cho trang nào, an toàn hơn giữ danh sách cũ.
    for (list, origins) in [
        (&CUSTOM_ORIGINS, db.active_web_origins()),
        (&PRINT_ORIGINS, db.declared_web_origins()),
    ] {
        let origins = origins.unwrap_or_else(|e| {
            eprintln!("[web-sync] Không đọc được danh sách trang web cài riêng: {e}");
            Vec::new()
        });
        *list.write().unwrap_or_else(|e| e.into_inner()) = origins;
    }
}

/// Danh sách trang web là biến chung: các test ghi vào phải chạy lần lượt.
#[cfg(test)]
pub(crate) fn lock_origins_for_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn contains(list: &RwLock<Vec<String>>, origin: &str) -> bool {
    let origins = list.read().unwrap_or_else(|e| e.into_inner());
    origins.iter().any(|o| o == origin)
}

/// Được gọi các đường in. Rộng hơn `origin_allowed`: không cần có tài khoản.
pub(crate) fn print_allowed(origin: &str) -> bool {
    origin_allowed(origin) || contains(&PRINT_ORIGINS, origin)
}

/// Số hóa đơn tối đa web lấy trong một lần.
const MAX_PULL: usize = 100;

static HUB: LazyLock<Arc<WebSyncHub>> = LazyLock::new(Default::default);

pub fn hub() -> Arc<WebSyncHub> {
    HUB.clone()
}

pub fn notify_changed(tax_code: &str) {
    HUB.notify_changed(tax_code);
    emit_changed();
}

/// Tin `activity`: dịch vụ có đang chạy và các tác vụ của mã số thuế này.
fn activity_message(running: bool, tasks: &[TaskProgress]) -> Value {
    let tasks: Vec<Value> = tasks
        .iter()
        .map(|t| {
            json!({
                "task": t.task,
                "completed": t.completed,
                "total": t.total,
                "invoiceTypes": t.invoice_types,
                "fromDate": t.invoice_date,
                "toDate": t.invoice_date_to,
                "message": t.message,
                "invoiceSerial": t.invoice_serial,
                "invoiceNumber": t.invoice_number,
                "error": t.error,
            })
        })
        .collect();
    json!({ "type": "activity", "data": { "running": running, "tasks": tasks } })
}

/// Gửi các tác vụ đang chạy tới những trang đang mở mã số thuế này.
pub fn notify_activity(tax_code: &str) {
    // Đọc và gửi trong cùng một khóa: nhiều tác vụ báo cùng lúc thì tin gửi sau
    // luôn là tin mới hơn, trang web không bị kẹt ở danh sách cũ.
    static ORDER: Mutex<()> = Mutex::new(());
    let _order = ORDER.lock().unwrap_or_else(|e| e.into_inner());

    if !HUB.has_client(tax_code) {
        return;
    }
    let Some(app) = APP_HANDLE.get() else { return };
    let (Some(manager), Some(store)) = (
        app.try_state::<TaxSyncWorkerManager>(),
        app.try_state::<ProgressStore>(),
    ) else {
        return;
    };
    let message = activity_message(manager.is_running(), &store.running_of(tax_code));
    HUB.broadcast(tax_code, &message);
}

/// Dịch vụ vừa chạy hoặc dừng: báo cho mọi trang, kèm số liệu vì bên được
/// quyền tự động đồng bộ (tray hay web) có thể đã đổi.
pub fn service_changed(running: bool) {
    HUB.set_service_running(running);
    let tax_codes: std::collections::BTreeSet<String> =
        HUB.web_apps().into_iter().map(|a| a.tax_code).collect();
    for tax_code in tax_codes {
        notify_activity(&tax_code);
        HUB.notify_changed(&tax_code);
    }
    emit_changed();
}

/// Báo bảng điều khiển của tray tải lại danh sách web app và số liệu.
fn emit_changed() {
    if let Some(app) = APP_HANDLE.get() {
        let _ = app.emit("web-apps-changed", ());
    }
}

pub fn menu_text() -> String {
    format!("Web app đã kết nối: {}", HUB.web_apps().len())
}

/// Có web vừa kết nối hoặc ngắt.
fn connections_changed() {
    emit_changed();
    if let Some(app) = APP_HANDLE.get() {
        // Đếm ngay trên main thread để các lượt chạy gần nhau không ghi số cũ.
        let _ = app.run_on_main_thread(|| {
            if let Some(item) = WEB_APPS_MENU.get() {
                let _ = item.set_text(menu_text());
            }
        });
    }
}

pub fn router() -> Router {
    Router::new().route("/web-sync", get(upgrade))
}

pub(crate) fn origin_allowed(origin: &str) -> bool {
    if WEB_ORIGINS.contains(&origin) || contains(&CUSTOM_ORIGINS, origin) {
        return true;
    }
    // Bản dev của tray cho phép thêm trang web dev và web chạy bằng Vite trên máy lập trình.
    cfg!(debug_assertions)
        && (DEV_WEB_ORIGINS.contains(&origin)
            || url::Url::parse(origin)
                .ok()
                .and_then(|url| url.host_str().map(|h| h == "localhost" || h == "127.0.0.1"))
                .unwrap_or(false))
}

async fn upgrade(headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let origin = headers.get(ORIGIN).and_then(|v| v.to_str().ok());
    let Some(origin) = origin.filter(|o| origin_allowed(o)).map(str::to_string) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    ws.on_upgrade(move |socket| serve(socket, origin))
}

/// Lỗi trả về web: `code` để web chọn thông báo, `message` để ghi log.
#[derive(Debug, Serialize)]
pub(crate) struct ApiError {
    code: &'static str,
    pub(crate) message: String,
}

impl ApiError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

pub(crate) fn internal(error: impl ToString) -> ApiError {
    ApiError::new("INTERNAL", error.to_string())
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    id: u64,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hello {
    tax_code: String,
    /// Mã cửa hàng vaShop hoặc mã đơn vị vaOne.
    store_code: String,
    /// Chỉ trang vaOne gửi: mã truy cập đã đăng nhập, để trống nếu không biết.
    tenant_code: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListRequest {
    #[serde(flatten)]
    filter: UnsyncedFilter,
    page: u32,
    page_size: u32,
}

#[derive(Deserialize)]
struct PullRequest {
    keys: Vec<InvoiceKey>,
}

#[derive(Deserialize)]
struct MarkRequest {
    keys: Vec<InvoiceKey>,
    success: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct SaveResult {
    success: bool,
    error: Option<String>,
}

fn parse<T: DeserializeOwned>(data: Value) -> Result<T, ApiError> {
    serde_json::from_value(data).map_err(|e| ApiError::new("BAD_REQUEST", e.to_string()))
}

/// Phiên làm việc trên một mã số thuế: một kết nối web sau khi `hello`, hoặc
/// một lượt thao tác từ bảng điều khiển của tray.
#[derive(Clone)]
pub(crate) struct Session {
    client_id: u64,
    tax_code: String,
    store_code: String,
    /// Mã truy cập (tenant) của trang vaOne; None: trang vaShop.
    vaone_tenant: Option<String>,
    db: Database,
    invoices: InvoiceDatabaseManager,
    hub: Arc<WebSyncHub>,
}

async fn serve(socket: WebSocket, origin: String) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let mut session: Option<Session> = None;

    loop {
        tokio::select! {
            message = rx.recv() => {
                let Some(message) = message else { break };
                if sender.send(Message::Text(message.into())).await.is_err() {
                    break;
                }
            }
            message = receiver.next() => {
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(request) = serde_json::from_str::<Request>(&text) else { continue };
                if request.kind == "saveResult" {
                    if let (Some(s), Ok(r)) = (&session, parse::<SaveResult>(request.data)) {
                        let result = if r.success { Ok(()) } else { Err(r.error.unwrap_or_default()) };
                        s.hub.resolve_save(s.client_id, request.id, result);
                    }
                    continue;
                }
                let result = if request.kind == "hello" {
                    hello(request.data, &origin, &tx, &mut session).await
                } else if let Some(session) = session.clone() {
                    run_blocking(move || Ok(session.handle(&request.kind, request.data)))
                        .await
                        .unwrap_or_else(|e| Err(internal(e)))
                } else {
                    Err(ApiError::new("BAD_REQUEST", "Chưa gửi hello"))
                };
                let reply = match result {
                    Ok(data) => json!({ "type": "reply", "id": request.id, "ok": true, "data": data }),
                    Err(error) => json!({ "type": "reply", "id": request.id, "ok": false, "error": error }),
                };
                let _ = tx.send(reply.to_string());
            }
        }
    }

    if let Some(session) = session {
        session.hub.disconnect(session.client_id);
        connections_changed();
    }
}

/// Phiên thao tác từ bảng điều khiển của tray trên một web app.
pub(crate) fn tray_session(app: &AppHandle, tax_code: String, store_code: String) -> Session {
    let hub = hub();
    Session {
        client_id: hub.next_id(),
        vaone_tenant: hub.vaone_tenant(&tax_code, &store_code),
        tax_code,
        store_code,
        db: app.state::<Database>().inner().clone(),
        invoices: app.state::<InvoiceDatabaseManager>().inner().clone(),
        hub,
    }
}

async fn hello(
    data: Value,
    origin: &str,
    tx: &mpsc::UnboundedSender<String>,
    session: &mut Option<Session>,
) -> Result<Value, ApiError> {
    if session.is_some() {
        return Err(ApiError::new("BAD_REQUEST", "Đã gửi hello"));
    }
    let hello: Hello = parse(data)?;
    let tax_code = hello.tax_code.trim().to_string();
    if tax_code.is_empty() {
        return Err(ApiError::new("BAD_REQUEST", "Thiếu mã số thuế"));
    }

    // Server chạy trước khi mở xong database: web sẽ tự kết nối lại.
    let starting = || ApiError::new("STARTING", "Ứng dụng đang khởi động");
    let app = APP_HANDLE.get().ok_or_else(starting)?;
    let db = app.try_state::<Database>().ok_or_else(starting)?;
    let invoices = app
        .try_state::<InvoiceDatabaseManager>()
        .ok_or_else(starting)?;

    let hub = hub();
    let new_session = Session {
        client_id: hub.connect(
            &tax_code,
            &hello.store_code,
            hello.tenant_code.as_deref(),
            origin,
            tx.clone(),
        ),
        tax_code,
        store_code: hello.store_code,
        vaone_tenant: hello.tenant_code,
        db: db.inner().clone(),
        invoices: invoices.inner().clone(),
        hub,
    };
    *session = Some(new_session.clone());
    connections_changed();
    notify_activity(&new_session.tax_code);
    web_receive::resend(&new_session.hub, &new_session.tax_code, &new_session.store_code);

    let stats = run_blocking(move || Ok(new_session.stats()))
        .await
        .unwrap_or_else(|e| Err(internal(e)));
    // Có thêm đường gửi: đẩy ngay hóa đơn đang chờ.
    if let Some(manager) = app.try_state::<TaxSyncWorkerManager>() {
        manager.notify_upload();
    }
    stats
}

impl Session {
    fn handle(&self, kind: &str, data: Value) -> Result<Value, ApiError> {
        match kind {
            "getStats" => self.stats(),
            "listUnsynced" => {
                let r: ListRequest = parse(data)?;
                let (items, total) = self
                    .invoice_db()?
                    .get_unsynced_invoices(&r.filter, r.page, r.page_size)
                    .map_err(internal)?;
                Ok(json!({ "items": items, "total": total }))
            }
            "listUnsyncedKeys" => {
                let filter: UnsyncedFilter = parse(data)?;
                let keys = self
                    .invoice_db()?
                    .get_unsynced_keys(&filter)
                    .map_err(internal)?;
                Ok(json!({ "keys": keys }))
            }
            // Web tự đồng bộ cũng theo cỡ lô và khoảng nghỉ khai báo ở Cài đặt.
            "getUploadSettings" => {
                let settings = self.db.load_sync_settings().map_err(internal)?;
                Ok(json!({
                    "batchSize": settings.upload_batch_size,
                    "delayMs": settings.upload_delay_ms,
                }))
            }
            // Chỉ mở đúng một trang cố định, web không chọn được trang khác.
            "openDashboard" => {
                navigate_to_route("/dashboard");
                Ok(Value::Null)
            }
            "receiveSupplier" => {
                let request: web_receive::OpenRequest = parse(data)?;
                request
                    .validate()
                    .map_err(|e| ApiError::new("BAD_REQUEST", e))?;
                if !request.supported() {
                    return Err(ApiError::new("NOT_SUPPORTED", "Chưa hỗ trợ nhà cung cấp này"));
                }
                if web_receive::is_running(&self.tax_code, &self.store_code) {
                    return Err(ApiError::new("BUSY", "Đang nhận hóa đơn từ nhà cung cấp"));
                }
                web_receive::receive(&self.tax_code, &self.store_code, request)
                    .map_err(|e| ApiError::new("STARTING", e))?;
                Ok(Value::Null)
            }
            // Đăng nhập lại hoặc đổi tài khoản nhà cung cấp.
            "loginSupplier" => {
                let request: web_receive::LoginRequest = parse(data)?;
                request
                    .validate()
                    .map_err(|e| ApiError::new("BAD_REQUEST", e))?;
                if web_receive::is_running(&self.tax_code, &self.store_code) {
                    return Err(ApiError::new("BUSY", "Đang nhận hóa đơn từ nhà cung cấp"));
                }
                web_receive::login(&self.tax_code, &self.store_code, request)
                    .map_err(|e| ApiError::new("STARTING", e))?;
                Ok(Value::Null)
            }
            "logoutSupplier" => {
                if web_receive::is_running(&self.tax_code, &self.store_code) {
                    return Err(ApiError::new("BUSY", "Đang nhận hóa đơn từ nhà cung cấp"));
                }
                web_receive::logout(&self.tax_code);
                Ok(Value::Null)
            }
            // Người dùng bấm xem trên trang web: mở trang theo dõi của tray.
            "openSupplierSync" => {
                navigate_to_route("/supplier-sync");
                Ok(Value::Null)
            }
            "cancelSupplier" => {
                web_receive::cancel(&self.tax_code, &self.store_code);
                Ok(Value::Null)
            }
            "retrySupplier" => {
                web_receive::retry(&self.tax_code, &self.store_code)
                    .map_err(|e| ApiError::new("BAD_REQUEST", e))?;
                Ok(Value::Null)
            }
            "pullInvoices" => self.pull(parse(data)?),
            "markResult" => self.mark(parse(data)?),
            _ => Err(ApiError::new("BAD_REQUEST", format!("Không hỗ trợ {kind}"))),
        }
    }

    pub(crate) fn account(&self) -> Result<Option<TaxAccount>, ApiError> {
        let accounts = self.db.get_tax_accounts().map_err(internal)?;
        Ok(accounts.into_iter().find(|a| a.tax_code == self.tax_code))
    }

    fn web_can_sync(&self, account: &TaxAccount) -> bool {
        web_can_sync(
            account,
            &self.store_code,
            self.vaone_tenant.as_deref(),
            self.hub.service_running(),
        )
    }

    pub(crate) fn invoice_db(&self) -> Result<InvoiceDatabase, ApiError> {
        if self.account()?.is_none() {
            return Err(ApiError::new("NOT_FOUND", "Chưa khai báo mã số thuế này"));
        }
        InvoiceDatabase::open_existing(&self.invoices.base_dir, &self.tax_code).map_err(internal)
    }

    pub(crate) fn stats(&self) -> Result<Value, ApiError> {
        let Some(account) = self.account()? else {
            return Ok(json!({ "found": false, "suppliers": web_receive::SUPPLIERS }));
        };
        let db = self.invoice_db()?;
        let counts: InvoiceCounts = db.get_invoice_counts().map_err(internal)?;
        let groups = db.get_invoice_stats(&self.tax_code).map_err(internal)?.groups;
        let by_type: Vec<Value> = (1..=4)
            .map(|invoice_type| {
                let (mut total, mut unsynced) = (0, 0);
                for g in groups.iter().filter(|g| g.invoice_type == invoice_type) {
                    total += g.count;
                    if g.detail_status == "completed" && g.upload_status != "completed" {
                        unsynced += g.count;
                    }
                }
                json!({ "invoiceType": invoice_type, "total": total, "unsynced": unsynced })
            })
            .collect();

        Ok(json!({
            "found": true,
            "suppliers": web_receive::SUPPLIERS,
            "enabled": account.enabled,
            "autoSync": account.auto_sync,
            "typeApp": account.type_app,
            // Tự động đồng bộ về chính cửa hàng (đơn vị) đang mở hay về nơi khác.
            "autoSyncHere": account.auto_sync
                && is_target_store(&account, &self.store_code, self.vaone_tenant.as_deref()),
            "webCanSync": self.web_can_sync(&account),
            "authError": account.auth_blocked.then(|| account.last_auth_error.unwrap_or_default()),
            // SQLite lưu giờ UTC dạng "YYYY-MM-DD HH:MM:SS".
            "lastScanAt": account.updated_at.map(|t| t.replacen(' ', "T", 1) + "Z"),
            "total": counts.total,
            "pendingDetail": counts.pending_detail + counts.failed_detail,
            "unsynced": counts.pending_upload + counts.failed_upload,
            "failed": counts.failed_upload,
            "byType": by_type,
        }))
    }

    /// Giao dữ liệu đầy đủ của các hóa đơn được chọn để web tự lưu.
    fn pull(&self, request: PullRequest) -> Result<Value, ApiError> {
        if request.keys.is_empty() || request.keys.len() > MAX_PULL {
            return Err(ApiError::new(
                "BAD_REQUEST",
                format!("Mỗi lần lấy từ 1 đến {MAX_PULL} hóa đơn"),
            ));
        }
        let db = self.invoice_db()?;
        let busy = || ApiError::new("BUSY", "Mã số thuế đang được đồng bộ ở nơi khác");
        if !self.hub.begin_manual(self.client_id, &self.tax_code) {
            return Err(busy());
        }
        // Kiểm tra sau khi giữ quyền để không chen vào lượt tự động vừa bật.
        let result = (|| {
            if self.account()?.is_some_and(|a| !self.web_can_sync(&a)) {
                return Err(ApiError::new("AUTO_SYNC_ON", "Tự động đồng bộ đang bật"));
            }
            db.get_unsynced_by_keys(&request.keys).map_err(internal)
        })();
        match result {
            Ok(batch) if !batch.is_empty() => {
                let keys: Vec<InvoiceKey> = batch
                    .iter()
                    .map(|i| InvoiceKey {
                        invoice_type: i.invoice_type,
                        invoice_key: i.invoice_key.clone(),
                    })
                    .collect();
                Ok(json!({ "keys": keys, "payload": upload_payload(&batch) }))
            }
            other => {
                self.hub.end_manual(self.client_id, &self.tax_code);
                other.map(|_| json!({ "keys": [], "payload": null }))
            }
        }
    }

    /// Ghi trạng thái theo kết quả lưu web báo về và trả quyền đồng bộ.
    fn mark(&self, request: MarkRequest) -> Result<Value, ApiError> {
        let result = self.invoice_db().and_then(|db| {
            let error = request.error.as_deref().unwrap_or("Web lưu hóa đơn thất bại");
            for key in &request.keys {
                if request.success {
                    db.set_upload_completed(&self.tax_code, key.invoice_type, &key.invoice_key)
                } else {
                    db.set_upload_failed(&self.tax_code, key.invoice_type, &key.invoice_key, error)
                }
                .map_err(internal)?;
            }
            Ok(json!({ "marked": request.keys.len() }))
        });
        self.hub.end_manual(self.client_id, &self.tax_code);
        self.hub.notify_changed(&self.tax_code);
        emit_changed();
        result
    }

    /// Bảng điều khiển của tray đồng bộ một lô: nhờ web app đang mở lưu rồi ghi
    /// trạng thái, theo đúng các bước web tự đồng bộ.
    pub(crate) async fn sync_via_web(&self, keys: Vec<InvoiceKey>) -> Result<Value, ApiError> {
        let result = self.sync_batch(keys).await;
        // Trả quyền đồng bộ kể cả khi dừng giữa chừng.
        self.hub.disconnect(self.client_id);
        result
    }

    async fn sync_batch(&self, keys: Vec<InvoiceKey>) -> Result<Value, ApiError> {
        let tab = self
            .hub
            .find_tab(&self.tax_code, &self.store_code)
            .ok_or_else(|| ApiError::new("OFFLINE", "Web app đã ngắt kết nối"))?;
        let session = self.clone();
        let mut pulled = run_blocking(move || Ok(session.pull(PullRequest { keys })))
            .await
            .map_err(internal)??;
        let keys: Vec<InvoiceKey> = parse(pulled["keys"].take())?;
        let count = keys.len();
        if count == 0 {
            // Các hóa đơn này đã được đồng bộ từ trước.
            return Ok(json!({ "saved": 0, "failed": 0 }));
        }

        let error = self
            .hub
            .save_to(tab, &pulled["payload"])
            .await
            .err()
            .map(|e| e.to_string());
        let request = MarkRequest {
            keys,
            success: error.is_none(),
            error: error.clone(),
        };
        let session = self.clone();
        run_blocking(move || Ok(session.mark(request)))
            .await
            .map_err(internal)??;
        let (saved, failed) = if error.is_none() { (count, 0) } else { (0, count) };
        Ok(json!({ "saved": saved, "failed": failed, "error": error }))
    }
}
