//! Sổ các trang web vaShop, vaOne đang kết nối và quyền đẩy hóa đơn theo mã số thuế.

use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, MutexGuard,
};
use std::time::Duration;

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use vaone_tax_sync::{models::TaxAccount, worker::WebUploader};

/// Thời gian chờ web lưu xong một lô; dài hơn thời gian chờ API phía web.
const SAVE_TIMEOUT: Duration = Duration::from_secs(120);

const WEB_CLOSED: &str = "Trang web đã đóng";

/// Web đã nhận lô nhưng không lưu được, khác với lỗi kết nối tới trang web.
#[derive(Debug)]
pub struct SaveRejected(pub String);

impl std::fmt::Display for SaveRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Web lưu hóa đơn thất bại: {}", self.0)
    }
}

impl std::error::Error for SaveRejected {}

const TYPE_APP_SHOP: &str = "vaShop";
const TYPE_APP_ONE: &str = "vaOne";

struct Client {
    id: u64,
    tax_code: String,
    store_code: String,
    /// Mã truy cập (tenant) của trang vaOne; None: trang vaShop.
    vaone_tenant: Option<String>,
    origin: String,
    connected_at: DateTime<Utc>,
    tx: mpsc::UnboundedSender<String>,
    /// Lần lưu tự động gần nhất bị lỗi (vd. người dùng không có quyền nhập
    /// hóa đơn): không giao việc cho trang này nữa cho tới khi kết nối lại.
    save_failed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lease {
    /// Bộ đồng bộ tự động đang đẩy.
    Auto,
    /// Người dùng đang tự đồng bộ, trên trang web hoặc bảng điều khiển của tray.
    Web(u64),
}

struct Waiting {
    client_id: u64,
    reply: oneshot::Sender<std::result::Result<(), String>>,
}

/// Một cửa hàng đang mở web; nhiều tab của cùng cửa hàng tính là một.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebApp {
    pub tax_code: String,
    pub store_code: String,
    pub origin: String,
    pub tabs: usize,
    /// Lúc tab đầu tiên kết nối.
    pub connected_at: DateTime<Utc>,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    /// Kết nối mới nhất nằm cuối.
    clients: Vec<Client>,
    leases: HashMap<String, Lease>,
    waiting: HashMap<u64, Waiting>,
}

#[derive(Default)]
pub struct WebSyncHub {
    inner: Mutex<Inner>,
    /// Dịch vụ đồng bộ của tray đang chạy (không bị tạm dừng).
    service_running: AtomicBool,
}

fn is_app(client: &Client, tax_code: &str, store_code: &str) -> bool {
    client.tax_code == tax_code
        && client
            .store_code
            .trim()
            .eq_ignore_ascii_case(store_code.trim())
}

fn serves(client: &Client, account: &TaxAccount) -> bool {
    client.tax_code == account.tax_code
        && is_target_store(account, &client.store_code, client.vaone_tenant.as_deref())
        // Không đăng nhập thẳng được thì web là đường gửi duy nhất: vẫn thử lại.
        && (!client.save_failed || account.app_auth_blocked)
}

/// Tài khoản được khai báo tự động đồng bộ về đúng nơi trang web đang mở hay không.
/// Hai cửa hàng (đơn vị) có thể dùng chung một mã số thuế.
/// - vaShop: `store_code` là mã cửa hàng, trùng mã truy cập của tài khoản.
/// - vaOne (có `vaone_tenant`): `store_code` là mã đơn vị, chỉ duy nhất trong một
///   tenant nên phải đúng cả mã truy cập lẫn đơn vị.
pub fn is_target_store(
    account: &TaxAccount,
    store_code: &str,
    vaone_tenant: Option<&str>,
) -> bool {
    let same = |declared: &Option<String>, web: &str| {
        let declared = declared.as_deref().unwrap_or("").trim();
        !declared.is_empty() && declared.eq_ignore_ascii_case(web.trim())
    };
    match vaone_tenant {
        None => account.type_app == TYPE_APP_SHOP && same(&account.access_code, store_code),
        Some(tenant) => {
            account.type_app == TYPE_APP_ONE
                && same(&account.access_code, tenant)
                && same(&account.org_unit, store_code)
        }
    }
}

/// Web có được tự đẩy hóa đơn của mã số thuế này không, khi cả tray và web đều
/// có thể bật tự động đồng bộ. Mỗi lúc chỉ một bên đẩy, tray được ưu tiên:
/// - Tray không bật: web đẩy.
/// - Tray bật về chính cửa hàng này: web chỉ đẩy thay khi tray không chạy được
///   (tạm dừng dịch vụ, tắt tài khoản), nếu không hóa đơn sẽ không ai đẩy.
/// - Tray bật sang nơi khác: web không đẩy, kể cả lúc tray tạm dừng, vì mỗi hóa
///   đơn chỉ được đồng bộ về một nơi và người dùng đã chọn nơi đó.
pub fn web_can_sync(
    account: &TaxAccount,
    store_code: &str,
    vaone_tenant: Option<&str>,
    service_running: bool,
) -> bool {
    !account.auto_sync
        || (is_target_store(account, store_code, vaone_tenant)
            && !(account.enabled && service_running))
}

impl WebSyncHub {
    pub fn set_service_running(&self, running: bool) {
        self.service_running.store(running, Ordering::SeqCst);
    }

    pub fn service_running(&self) -> bool {
        self.service_running.load(Ordering::SeqCst)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn next_id(&self) -> u64 {
        let mut inner = self.lock();
        inner.next_id += 1;
        inner.next_id
    }

    pub fn web_apps(&self) -> Vec<WebApp> {
        let mut apps: Vec<WebApp> = Vec::new();
        for client in &self.lock().clients {
            match apps
                .iter_mut()
                .find(|a| is_app(client, &a.tax_code, &a.store_code))
            {
                Some(app) => app.tabs += 1,
                None => apps.push(WebApp {
                    tax_code: client.tax_code.clone(),
                    store_code: client.store_code.clone(),
                    origin: client.origin.clone(),
                    tabs: 1,
                    connected_at: client.connected_at,
                }),
            }
        }
        apps
    }

    /// Tab mới nhất của một web app.
    pub fn find_tab(&self, tax_code: &str, store_code: &str) -> Option<u64> {
        self.lock()
            .clients
            .iter()
            .rev()
            .find(|c| is_app(c, tax_code, store_code))
            .map(|c| c.id)
    }

    /// Mã truy cập vaOne của tab mới nhất; None khi là trang vaShop.
    pub fn vaone_tenant(&self, tax_code: &str, store_code: &str) -> Option<String> {
        self.lock()
            .clients
            .iter()
            .rev()
            .find(|c| is_app(c, tax_code, store_code))
            .and_then(|c| c.vaone_tenant.clone())
    }

    pub fn connect(
        &self,
        tax_code: &str,
        store_code: &str,
        vaone_tenant: Option<&str>,
        origin: &str,
        tx: mpsc::UnboundedSender<String>,
    ) -> u64 {
        let id = self.next_id();
        let mut inner = self.lock();
        inner.clients.push(Client {
            id,
            tax_code: tax_code.to_string(),
            store_code: store_code.to_string(),
            vaone_tenant: vaone_tenant.map(str::to_string),
            origin: origin.to_string(),
            connected_at: Utc::now(),
            tx,
            save_failed: false,
        });
        id
    }

    /// Bỏ kết nối: trả quyền đang giữ và báo lỗi cho lô đang chờ web lưu.
    pub fn disconnect(&self, client_id: u64) {
        let mut inner = self.lock();
        inner.clients.retain(|c| c.id != client_id);
        inner.leases.retain(|_, l| *l != Lease::Web(client_id));
        inner.waiting.retain(|_, w| w.client_id != client_id);
    }

    /// Báo cho các trang đang mở MST này tải lại số liệu.
    pub fn notify_changed(&self, tax_code: &str) {
        self.broadcast(tax_code, &json!({ "type": "statsChanged" }));
    }

    /// Gửi một tin tới mọi trang đang mở MST này.
    pub fn broadcast(&self, tax_code: &str, message: &Value) {
        let message = message.to_string();
        for client in self.lock().clients.iter().filter(|c| c.tax_code == tax_code) {
            let _ = client.tx.send(message.clone());
        }
    }

    /// Gửi một tin tới mọi tab đang mở đúng cửa hàng này.
    pub fn send_to_store(&self, tax_code: &str, store_code: &str, message: &Value) {
        let message = message.to_string();
        for client in self.lock().clients.iter().filter(|c| is_app(c, tax_code, store_code)) {
            let _ = client.tx.send(message.clone());
        }
    }

    pub fn has_client(&self, tax_code: &str) -> bool {
        self.lock().clients.iter().any(|c| c.tax_code == tax_code)
    }

    /// Web xin quyền tự đồng bộ. False khi bên khác đang đẩy MST này.
    pub fn begin_manual(&self, client_id: u64, tax_code: &str) -> bool {
        self.acquire(tax_code, Lease::Web(client_id))
    }

    pub fn end_manual(&self, client_id: u64, tax_code: &str) {
        self.release(tax_code, Lease::Web(client_id));
    }

    /// Kết quả web gửi lại cho một lô lưu tự động.
    pub fn resolve_save(
        &self,
        client_id: u64,
        request_id: u64,
        result: std::result::Result<(), String>,
    ) {
        let mut inner = self.lock();
        if inner.waiting.get(&request_id).map(|w| w.client_id) != Some(client_id) {
            return;
        }
        if let Some(waiting) = inner.waiting.remove(&request_id) {
            let _ = waiting.reply.send(result);
        }
    }

    fn acquire(&self, tax_code: &str, lease: Lease) -> bool {
        let mut inner = self.lock();
        *inner.leases.entry(tax_code.to_string()).or_insert(lease) == lease
    }

    fn release(&self, tax_code: &str, lease: Lease) {
        let mut inner = self.lock();
        if inner.leases.get(tax_code) == Some(&lease) {
            inner.leases.remove(tax_code);
        }
    }

    /// Gửi một lô sang một tab và chờ web báo đã lưu xong.
    pub async fn save_to(&self, client_id: u64, payload: &Value) -> Result<()> {
        let request_id = self.next_id();
        let (reply, result) = oneshot::channel();
        {
            let mut inner = self.lock();
            let message = json!({ "type": "saveInvoices", "id": request_id, "payload": payload });
            inner
                .clients
                .iter()
                .find(|c| c.id == client_id)
                .and_then(|c| c.tx.send(message.to_string()).ok())
                .ok_or_else(|| anyhow!(WEB_CLOSED))?;
            inner.waiting.insert(request_id, Waiting { client_id, reply });
        }

        match tokio::time::timeout(SAVE_TIMEOUT, result).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(error))) => Err(SaveRejected(error).into()),
            Ok(Err(_)) => Err(anyhow!("Trang web đã đóng khi đang lưu hóa đơn")),
            Err(_) => {
                self.lock().waiting.remove(&request_id);
                Err(anyhow!("Web không phản hồi khi lưu hóa đơn"))
            }
        }
    }

    fn mark_failed(&self, client_id: u64) {
        if let Some(client) = self.lock().clients.iter_mut().find(|c| c.id == client_id) {
            client.save_failed = true;
        }
    }
}

#[async_trait]
impl WebUploader for WebSyncHub {
    fn try_begin(&self, tax_code: &str) -> bool {
        self.acquire(tax_code, Lease::Auto)
    }

    fn finish(&self, tax_code: &str) {
        self.release(tax_code, Lease::Auto);
    }

    fn is_ready(&self, account: &TaxAccount) -> bool {
        self.lock().clients.iter().any(|c| serves(c, account))
    }

    async fn save(&self, account: &TaxAccount, payload: &Value) -> Result<()> {
        // Nhiều tab cùng mở thì chỉ giao cho tab mới nhất.
        let client_id = self
            .lock()
            .clients
            .iter()
            .rev()
            .find(|c| serves(c, account))
            .map(|c| c.id)
            .ok_or_else(|| anyhow!(WEB_CLOSED))?;
        let result = self.save_to(client_id, payload).await;
        if result.is_err() {
            self.mark_failed(client_id);
        }
        result
    }
}
