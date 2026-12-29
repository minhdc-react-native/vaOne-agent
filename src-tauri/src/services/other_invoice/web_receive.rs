//! Đồng bộ hóa đơn từ nhà cung cấp (M-Invoice, SaveInvoice) theo yêu cầu của
//! trang web vaShop, theo đúng cách nhận từ cơ quan thuế: tray tải về rồi gửi
//! từng lô `saveInvoices` để web lưu, tray không ghi hóa đơn.
//!
//! Web gửi `receiveSupplier` thì tray mở cửa sổ đăng nhập của nhà cung cấp (còn
//! phiên đăng nhập thì chạy luôn); nhận trực tiếp từ hóa đơn điện tử M-Invoice
//! thì dùng cấu hình web gửi kèm. Tải trang nào gửi trang đó, nên lỗi giữa chừng
//! vẫn giữ được phần đã lưu. Tiến độ báo về web bằng tin `supplierSync` và về
//! trang theo dõi của tray bằng event `supplier-sync`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{Emitter, Manager};
use vaone_tax_sync::{database::Database, settings::SyncSettings};

use super::m_invoice::fetch_m_page;
use super::m_invoice_direct::{self as direct, EInvoiceConfig, Mapped};
use super::save_invoice::fetch_save_page;
use super::supplier_login::{forget_renewed, SupplierLogin};
use super::upload_format::{
    finish, flatten_save_invoice, has_goods, invoice_number, is_cash_register, read_xml, serial,
};
use crate::commands::system::run_blocking;
use crate::services::web_sync::{
    self,
    hub::{SaveRejected, WebSyncHub},
};
use crate::state::APP_HANDLE;

/// Nghỉ giữa các lần gọi API nhà cung cấp, như luồng nhận cũ.
pub(super) const REQUEST_DELAY_MS: u64 = 100;
/// Nghỉ trước khi tải lại một trang bị lỗi mạng.
const FETCH_RETRY_SECONDS: [u64; 2] = [2, 5];
/// Tải XML lỗi liên tiếp chừng này lần thì thôi, dùng dữ liệu của danh sách.
const MAX_XML_ERRORS: u32 = 3;
/// Web từ chối liên tiếp chừng này hóa đơn thì dừng: lỗi chung (hết quyền...)
/// chứ không phải do từng hóa đơn.
const MAX_REJECTED: usize = 5;
/// Gửi một lô không tới được web liên tiếp chừng này lần thì dừng.
const MAX_SEND_ERRORS: usize = 2;
/// Chờ người dùng mở lại trang web.
const WAIT_WEB_SECONDS: u32 = 10 * 60;
/// Chờ nơi khác gửi xong hóa đơn của cùng mã số thuế.
const WAIT_TURN_SECONDS: u32 = 60;
/// Số hóa đơn lỗi liệt kê trong một lượt.
const MAX_FAILURES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Supplier {
    /// M-Invoice, kho hóa đơn M-SMI (qlhd.minvoice.com.vn).
    #[serde(rename = "M-SMI")]
    MSmi,
    /// M-Invoice, nhận trực tiếp từ hệ thống hóa đơn điện tử của cửa hàng.
    #[serde(rename = "M-INVOICE")]
    MInvoice,
    #[serde(rename = "SAVE-INVOICE")]
    SaveInvoice,
}

impl Supplier {
    /// Hai nguồn của M-Invoice là một nhà cung cấp.
    fn provider(self) -> &'static str {
        match self {
            Self::MSmi | Self::MInvoice => "M-Invoice",
            Self::SaveInvoice => "SaveInvoice",
        }
    }

    /// Nguồn ghi vào hóa đơn (`nguonHDon`).
    fn invoice_source(self) -> &'static str {
        match self {
            Self::MSmi => "M-SMI",
            Self::MInvoice => "Minvoice",
            Self::SaveInvoice => "SaveInvoice",
        }
    }
}

/// Gửi kèm số liệu để web biết bản plugin này nhận được từ đâu. API nhập hóa đơn
/// của vaShop tự bỏ qua hóa đơn đã có nên nhận lại không bị ghi hai lần.
pub const SUPPLIERS: [Supplier; 3] = [Supplier::MSmi, Supplier::MInvoice, Supplier::SaveInvoice];

/// Yêu cầu từ web: đồng bộ hóa đơn trong khoảng ngày.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequest {
    source: Supplier,
    #[serde(default)]
    username: String,
    #[serde(flatten)]
    range: Range,
    /// Chỉ có khi nhận trực tiếp từ hóa đơn điện tử M-Invoice.
    config: Option<EInvoiceConfig>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Range {
    /// 1: mua vào, 2: bán ra, 3: mua vào MTT, 4: bán ra MTT
    invoice_type: u8,
    /// YYYY-MM-DD
    from_date: String,
    to_date: String,
}

/// Yêu cầu từ web: chỉ đăng nhập (lại), chưa đồng bộ.
#[derive(Deserialize)]
pub struct LoginRequest {
    source: Supplier,
    username: String,
}

/// Phiên đăng nhập nhà cung cấp tray đang giữ. Trang đăng nhập chỉ giữ một phiên
/// trong bộ nhớ: đăng nhập nơi khác thì phiên cũ bị thay. Mở lại ứng dụng thì trang
/// chính tự đăng nhập lại nếu người dùng đã lưu mật khẩu.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    source: Supplier,
    tax_code: String,
    username: String,
}

/// Lệnh từ trang đăng nhập của tray khi đã có token.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    source: Supplier,
    tax_code: String,
    store_code: String,
    #[serde(default)]
    username: String,
    #[serde(flatten)]
    range: Range,
    token: String,
    /// Trống nếu người dùng không lưu mật khẩu.
    #[serde(default)]
    password: String,
    /// Mã tài khoản, chỉ SaveInvoice cần.
    #[serde(default)]
    id_account: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Status {
    /// Đã mở cửa sổ đăng nhập của nhà cung cấp.
    WaitingLogin,
    /// Đang đăng nhập và tải trang đầu.
    Fetching,
    /// Vừa tải vừa gửi.
    Saving,
    /// Trang web đã đóng, chờ mở lại để gửi tiếp.
    WaitingWeb,
    Done,
    /// Xong nhưng có hóa đơn lỗi.
    Partial,
    Cancelled,
    /// Dừng giữa chừng vì lỗi.
    Failed,
}

impl Status {
    fn running(self) -> bool {
        matches!(self, Self::Fetching | Self::Saving | Self::WaitingWeb)
    }

    fn finished(self) -> bool {
        !self.running() && self != Self::WaitingLogin
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ErrorCode {
    /// Nhà cung cấp từ chối phiên đăng nhập.
    LoginExpired,
    /// Không đăng nhập được bằng cấu hình hóa đơn điện tử.
    Config,
    /// Không tải được từ nhà cung cấp.
    Fetch,
    /// Web không lưu được.
    Save,
}

/// Một hóa đơn không lưu được.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Failure {
    serial: String,
    number: String,
    error: String,
    /// Web từ chối: gửi lại được. False: dữ liệu của nhà cung cấp bị thiếu.
    retry: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    id: u64,
    source: Supplier,
    /// Tên đăng nhập đã dùng; lịch sử của bản cũ không có.
    #[serde(default)]
    account: String,
    #[serde(flatten)]
    range: Range,
    status: Status,
    /// None: chưa tải xong nên chưa biết tổng số.
    total: Option<usize>,
    /// Số hóa đơn đúng loại đã tải về.
    found: usize,
    saved: usize,
    failed: usize,
    /// Chưa ký hoặc không phải hóa đơn điện tử.
    skipped: usize,
    failures: Vec<Failure>,
    /// Số hóa đơn gửi lại được ngay, không phải tải lại.
    retryable: usize,
    /// Số lô đã gửi, và cỡ lô đang dùng.
    batches: usize,
    batch_size: Option<usize>,
    error_code: Option<ErrorCode>,
    error: Option<String>,
    started_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

/// Một lượt trên trang theo dõi của tray.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    tax_code: String,
    store_code: String,
    #[serde(flatten)]
    state: State,
}

/// Hóa đơn chưa lưu được, chỉ giữ trong bộ nhớ.
#[derive(Default)]
struct Unsaved {
    /// Web từ chối, đã tính vào `failed`.
    rejected: Vec<Value>,
    /// Đã tải về nhưng chưa gửi khi phải dừng.
    unsent: Vec<Value>,
}

struct Job {
    tax_code: String,
    store_code: String,
    cancel: AtomicBool,
    state: Mutex<State>,
    unsaved: Mutex<Unsaved>,
}

/// Các lượt đồng bộ, mới nhất nằm cuối.
static JOBS: LazyLock<Mutex<VecDeque<Arc<Job>>>> = LazyLock::new(Default::default);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn database() -> Option<Database> {
    let app = APP_HANDLE.get()?;
    app.try_state::<Database>().map(|db| db.inner().clone())
}

/// Đọc lịch sử khi mở ứng dụng. Lượt đang dở lúc thoát thì coi như đã dừng.
pub fn load_history(db: &Database) {
    let rows = db.get_supplier_syncs().unwrap_or_else(|e| {
        eprintln!("[supplier-sync] Không đọc được lịch sử: {e}");
        Vec::new()
    });
    let mut jobs = lock(&JOBS);
    for view in rows
        .iter()
        .filter_map(|row| serde_json::from_str::<JobView>(row).ok())
    {
        NEXT_ID.fetch_max(view.state.id + 1, Ordering::Relaxed);
        jobs.push_back(Arc::new(Job::restore(view)));
    }
}

/// Trang đăng nhập của tray vừa có phiên mới. Nguồn khác (cơ quan thuế) cũng thay
/// phiên của nhà cung cấp.
pub fn logged_in(source: &str, tax_code: &str, username: &str) {
    forget_renewed();
    let source = serde_json::from_value::<Supplier>(source.into()).ok();
    set_session(
        &web_sync::hub(),
        source.map(|source| Session {
            source,
            tax_code: tax_code.into(),
            username: username.into(),
        }),
    );
}

fn set_session(hub: &WebSyncHub, session: Option<Session>) {
    let old = std::mem::replace(&mut *lock(&SESSION), session.clone());
    let mut tax_codes: Vec<String> = old.into_iter().chain(session).map(|s| s.tax_code).collect();
    tax_codes.dedup();
    for tax_code in tax_codes {
        hub.broadcast(&tax_code, &session_message(&tax_code));
    }
    if let Some(app) = APP_HANDLE.get() {
        let _ = app.emit("supplier-session", current_session());
    }
}

/// Đăng xuất theo yêu cầu của web: bỏ phiên và không tự đăng nhập lại nữa.
pub fn logout(tax_code: &str) {
    if !lock(&SESSION)
        .as_ref()
        .is_some_and(|s| s.tax_code == tax_code)
    {
        return;
    }
    forget_renewed();
    set_session(&web_sync::hub(), None);
    if let Some(app) = APP_HANDLE.get() {
        let _ = app.emit("supplier-logout", ());
    }
}

/// Phiên đang giữ, cho trang theo dõi của tray.
pub fn current_session() -> Option<Session> {
    lock(&SESSION).clone()
}

/// Nhà cung cấp từ chối phiên: lần sau phải đăng nhập lại.
fn drop_session(hub: &WebSyncHub, source: Supplier, tax_code: &str) {
    let current = lock(&SESSION).clone();
    if current.is_some_and(|s| s.source == source && s.tax_code == tax_code) {
        set_session(hub, None);
    }
}

fn has_session(source: Supplier, tax_code: &str, username: &str) -> bool {
    lock(&SESSION)
        .as_ref()
        .is_some_and(|s| s.source == source && s.tax_code == tax_code && s.username == username)
}

/// Tin `supplierSession`; data null: chưa đăng nhập cho mã số thuế này.
fn session_message(tax_code: &str) -> Value {
    let session = lock(&SESSION).clone().filter(|s| s.tax_code == tax_code);
    json!({
        "type": "supplierSession",
        "data": session.map(|s| json!({ "source": s.source, "username": s.username })),
    })
}

/// Lượt gần nhất của cửa hàng.
fn find_job(tax_code: &str, store_code: &str) -> Option<Arc<Job>> {
    lock(&JOBS)
        .iter()
        .rev()
        .find(|job| job.is_of(tax_code, store_code))
        .cloned()
}

fn find_by_id(id: u64) -> Option<Arc<Job>> {
    lock(&JOBS).iter().find(|job| job.state().id == id).cloned()
}

/// Số lượt giữ lại cho mỗi nhà cung cấp, khai báo ở Cài đặt.
fn history_limit() -> usize {
    let settings = database().and_then(|db| {
        db.load_sync_settings()
            .inspect_err(|e| eprintln!("[supplier-sync] Không đọc được cấu hình: {e}"))
            .ok()
    });
    settings.unwrap_or_default().supplier_history_limit as usize
}

/// Mỗi nhà cung cấp chỉ giữ `limit` lượt mới nhất; lượt đang chạy luôn được giữ.
fn trim_jobs(jobs: &mut VecDeque<Arc<Job>>, limit: usize) {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut kept = VecDeque::with_capacity(jobs.len());
    while let Some(job) = jobs.pop_back() {
        let count = counts.entry(job.state().source.provider()).or_default();
        *count += 1;
        if *count <= limit || job.running() {
            kept.push_front(job);
        }
    }
    *jobs = kept;
}

/// Bỏ các lượt cũ vượt quá số lượt khai báo, cả trong bộ nhớ lẫn SQLite.
pub fn trim_history() {
    let limit = history_limit();
    let ids: Vec<u64> = {
        let mut jobs = lock(&JOBS);
        trim_jobs(&mut jobs, limit);
        jobs.iter().map(|job| job.state().id).collect()
    };
    let Some(db) = database() else { return };
    if let Err(error) = db.keep_supplier_syncs(&ids) {
        eprintln!("[supplier-sync] Không xóa được lịch sử cũ: {error}");
    }
}

impl Job {
    fn new(
        tax_code: &str,
        store_code: &str,
        source: Supplier,
        account: &str,
        range: Range,
        status: Status,
    ) -> Self {
        Self {
            tax_code: tax_code.into(),
            store_code: store_code.into(),
            cancel: Default::default(),
            unsaved: Default::default(),
            state: Mutex::new(State {
                id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
                source,
                account: account.into(),
                range,
                status,
                total: None,
                found: 0,
                saved: 0,
                failed: 0,
                skipped: 0,
                failures: Vec::new(),
                retryable: 0,
                batches: 0,
                batch_size: None,
                error_code: None,
                error: None,
                started_at: Utc::now(),
                finished_at: None,
            }),
        }
    }

    fn restore(
        JobView {
            tax_code,
            store_code,
            mut state,
        }: JobView,
    ) -> Self {
        if !state.status.finished() {
            state.status = Status::Cancelled;
            state.error = Some("Ứng dụng đã thoát khi đang đồng bộ".into());
        }
        // Bản cũ lưu cả trang HTML trong lỗi.
        state.error = state.error.as_deref().map(short);
        // Nội dung hóa đơn chỉ nằm trong bộ nhớ nên không gửi lại được nữa.
        state.retryable = 0;
        Self {
            tax_code,
            store_code,
            cancel: Default::default(),
            unsaved: Default::default(),
            state: Mutex::new(state),
        }
    }

    fn is_of(&self, tax_code: &str, store_code: &str) -> bool {
        self.tax_code == tax_code
            && self
                .store_code
                .trim()
                .eq_ignore_ascii_case(store_code.trim())
    }

    fn view(&self) -> JobView {
        JobView {
            tax_code: self.tax_code.clone(),
            store_code: self.store_code.clone(),
            state: self.state(),
        }
    }

    fn state(&self) -> State {
        lock(&self.state).clone()
    }

    fn status(&self) -> Status {
        lock(&self.state).status
    }

    fn running(&self) -> bool {
        self.status().running()
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Báo cho trang web của cửa hàng và trang theo dõi của tray.
    fn send(&self, hub: &WebSyncHub) {
        let message = json!({ "type": "supplierSync", "data": self.state() });
        hub.send_to_store(&self.tax_code, &self.store_code, &message);
        if let Some(app) = APP_HANDLE.get() {
            let _ = app.emit("supplier-sync", self.view());
        }
    }

    fn save_history(&self) {
        let Some(db) = database() else { return };
        let view = self.view();
        let saved = serde_json::to_string(&view)
            .map_err(|e| e.to_string())
            .and_then(|data| {
                db.save_supplier_sync(view.state.id as i64, &data)
                    .map_err(|e| e.to_string())
            });
        if let Err(error) = saved {
            eprintln!("[supplier-sync] Không ghi được lịch sử: {error}");
        }
        trim_history();
    }

    fn update(&self, hub: &WebSyncHub, change: impl FnOnce(&mut State)) {
        let changed = {
            let mut state = lock(&self.state);
            let before = (state.status, state.saved, state.failed);
            change(&mut state);
            state.finished_at = match state.status.finished() {
                true => state.finished_at.or_else(|| Some(Utc::now())),
                false => None,
            };
            before != (state.status, state.saved, state.failed)
        };
        if changed {
            self.save_history();
        }
        self.send(hub);
    }

    fn set_status(&self, hub: &WebSyncHub, status: Status) {
        if self.status() != status {
            self.update(hub, |s| s.status = status);
        }
    }

    fn add_failure(&self, hub: &WebSyncHub, invoice: &Value, error: &str, retry: bool) {
        let failure = Failure {
            serial: serial(invoice).to_string(),
            number: invoice_number(invoice),
            error: short(error),
            retry,
        };
        self.update(hub, |s| {
            s.failed += 1;
            if s.failures.len() < MAX_FAILURES {
                s.failures.push(failure);
            }
        });
    }

    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        // Chưa chạy thì không có tiến trình nào đọc cờ dừng.
        if self.status() == Status::WaitingLogin {
            self.update(&web_sync::hub(), |s| s.status = Status::Cancelled);
        }
    }
}

/// Lỗi có thể kèm nguyên trang HTML của máy chủ: chỉ giữ phần trước đó (mã lỗi).
fn short(error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    let html = ["<!doctype", "<html", "<head", "<body"]
        .iter()
        .filter_map(|tag| lower.find(tag))
        .min();
    let text = error[..html.unwrap_or(error.len())].trim();
    match html {
        Some(_) if text.is_empty() => "Máy chủ trả về trang lỗi".into(),
        Some(_) => text.trim_end_matches(':').into(),
        None => text.chars().take(300).collect(),
    }
}

impl Range {
    fn validate(&self) -> Result<(), String> {
        if !(1..=4).contains(&self.invoice_type) {
            return Err(format!("Loại hóa đơn không hợp lệ: {}", self.invoice_type));
        }
        let parse = |date: &str| {
            NaiveDate::parse_from_str(date, "%Y-%m-%d")
                .map_err(|_| format!("Ngày không hợp lệ: {date}"))
        };
        if parse(&self.from_date)? > parse(&self.to_date)? {
            return Err("Từ ngày phải trước hoặc bằng đến ngày".into());
        }
        Ok(())
    }
}

impl OpenRequest {
    pub fn validate(&self) -> Result<(), String> {
        if self.source == Supplier::MInvoice {
            self.config
                .as_ref()
                .ok_or("Thiếu cấu hình hóa đơn điện tử")?
                .validate()?;
            if !matches!(self.range.invoice_type, 2 | 4) {
                return Err("Hóa đơn điện tử M-Invoice chỉ có hóa đơn bán ra".into());
            }
        } else if self.username.trim().is_empty() {
            return Err("Thiếu tên đăng nhập".into());
        }
        self.range.validate()
    }

    pub fn supported(&self) -> bool {
        SUPPLIERS.contains(&self.source)
    }
}

pub fn receive(tax_code: &str, store_code: &str, request: OpenRequest) -> Result<(), String> {
    if let (Supplier::MInvoice, Some(config)) = (request.source, request.config) {
        let username = config.username().to_string();
        let account = Account::Direct(config);
        return launch(
            tax_code,
            store_code,
            request.source,
            &username,
            request.range,
            account,
        );
    }
    let OpenRequest {
        source,
        username,
        range,
        ..
    } = request;
    let username = username.trim();
    let re_connect = !has_session(source, tax_code, username);
    open_login(
        tax_code,
        store_code,
        source,
        username,
        Some(&range),
        re_connect,
    )?;
    // Còn phiên đăng nhập thì trang đăng nhập có thể đã bắt đầu ngay.
    let job = {
        let mut jobs = lock(&JOBS);
        if jobs
            .iter()
            .any(|job| job.running() && job.is_of(tax_code, store_code))
        {
            return Ok(());
        }
        remove_waiting_login(&mut jobs, tax_code, store_code);
        let job = Arc::new(Job::new(
            tax_code,
            store_code,
            source,
            username,
            range,
            Status::WaitingLogin,
        ));
        jobs.push_back(job.clone());
        job
    };
    job.save_history();
    job.send(&web_sync::hub());
    Ok(())
}

/// Mở cửa sổ đăng nhập theo yêu cầu của web, kể cả khi đang có phiên.
pub fn login(tax_code: &str, store_code: &str, request: LoginRequest) -> Result<(), String> {
    open_login(
        tax_code,
        store_code,
        request.source,
        request.username.trim(),
        None,
        true,
    )
}

impl LoginRequest {
    pub fn validate(&self) -> Result<(), String> {
        if self.source == Supplier::MInvoice {
            return Err("Nguồn này không dùng cửa sổ đăng nhập".into());
        }
        if self.username.trim().is_empty() {
            return Err("Thiếu tên đăng nhập".into());
        }
        Ok(())
    }
}

/// Bỏ lượt đang chờ đăng nhập của cửa hàng, trả về mã của lượt đó.
fn remove_waiting_login(
    jobs: &mut VecDeque<Arc<Job>>,
    tax_code: &str,
    store_code: &str,
) -> Option<u64> {
    let index = jobs
        .iter()
        .position(|job| job.status() == Status::WaitingLogin && job.is_of(tax_code, store_code))?;
    jobs.remove(index).map(|job| job.state().id)
}

pub fn is_running(tax_code: &str, store_code: &str) -> bool {
    find_job(tax_code, store_code).is_some_and(|job| job.running())
}

/// Mở cửa sổ đăng nhập của nhà cung cấp. Đang còn phiên đăng nhập thì trang đó
/// không hiện mà nhận hóa đơn luôn. Không có khoảng ngày: chỉ đăng nhập.
fn open_login(
    tax_code: &str,
    store_code: &str,
    source: Supplier,
    username: &str,
    range: Option<&Range>,
    re_connect: bool,
) -> Result<(), String> {
    let window = APP_HANDLE
        .get()
        .and_then(|app| app.get_webview_window("main"))
        .ok_or("Ứng dụng đang khởi động")?;
    // Cửa sổ đang thu nhỏ thì set_focus không đưa lên được.
    let _ = window.unminimize();
    // Luôn chuyển trang, kể cả khi trang đăng nhập đang mở, để nhận tham số mới.
    window
        .emit(
            "tray-navigate",
            json!({
                "route": "/login",
                "data": {
                    "source": source,
                    "tenantId": format!("web-sync:{tax_code}"),
                    "taxCode": tax_code,
                    "storeCode": store_code,
                    "username": username,
                    "type": range.map(|r| r.invoice_type),
                    "fromDate": range.map(|r| &r.from_date),
                    "toDate": range.map(|r| &r.to_date),
                    "reConnect": re_connect,
                    // Chỉ đăng nhập (lại) thì luôn hiện form để đổi được tài khoản.
                    "autoLogin": range.is_some(),
                }
            }),
        )
        .map_err(|e| e.to_string())
}

pub fn cancel(tax_code: &str, store_code: &str) {
    if let Some(job) = find_job(tax_code, store_code) {
        job.stop();
    }
}

/// Trang vừa kết nối (vd. tải lại trang): cho biết phiên đăng nhập và lượt gần nhất.
pub fn resend(hub: &WebSyncHub, tax_code: &str, store_code: &str) {
    hub.send_to_store(tax_code, store_code, &session_message(tax_code));
    if let Some(job) = find_job(tax_code, store_code) {
        job.send(hub);
    }
}

/// Các lượt gần đây, mới nhất trước.
pub fn list() -> Vec<JobView> {
    lock(&JOBS).iter().rev().map(|job| job.view()).collect()
}

/// Dừng một lượt từ trang theo dõi.
pub fn cancel_by_id(id: u64) {
    if let Some(job) = find_by_id(id) {
        job.stop();
    }
}

pub fn retry_by_id(id: u64) -> Result<(), String> {
    retry_job(find_by_id(id).ok_or("Không tìm thấy lượt đồng bộ")?)
}

/// Gửi lại hóa đơn lỗi của lượt gần nhất.
pub fn retry(tax_code: &str, store_code: &str) -> Result<(), String> {
    retry_job(find_job(tax_code, store_code).ok_or("Không tìm thấy lượt đồng bộ")?)
}

fn retry_job(job: Arc<Job>) -> Result<(), String> {
    let hub = web_sync::hub();
    let invoices = {
        let jobs = lock(&JOBS);
        if jobs
            .iter()
            .any(|other| other.running() && other.is_of(&job.tax_code, &job.store_code))
        {
            return Err("Đang đồng bộ hóa đơn từ nhà cung cấp".into());
        }
        let invoices = job.take_unsaved();
        if invoices.is_empty() {
            return Err("Không còn hóa đơn để gửi lại. Hãy đồng bộ lại từ web.".into());
        }
        // Đổi trạng thái khi còn giữ khóa để không chạy hai lần.
        lock(&job.state).status = Status::Saving;
        invoices
    };
    job.save_history();
    job.send(&hub);
    tauri::async_runtime::spawn(async move {
        let mut pusher = Pusher::new(&hub, &job, upload_settings);
        pusher.pending.extend(invoices);
        let result = pusher.push(true).await;
        pusher.close(result, true);
    });
    Ok(())
}

/// Bắt đầu nhận ở nền khi đã đăng nhập. Đang nhận dở thì bỏ qua yêu cầu mới.
pub fn start(request: StartRequest) -> Result<(), String> {
    let StartRequest {
        source,
        tax_code,
        store_code,
        username,
        range,
        token,
        password,
        id_account,
    } = request;
    if source == Supplier::MInvoice {
        return Err("Nguồn này không dùng cửa sổ đăng nhập".into());
    }
    let account = Account::Login(SupplierLogin::new(
        source, &tax_code, &username, password, token, id_account,
    ));
    launch(&tax_code, &store_code, source, &username, range, account)
}

fn launch(
    tax_code: &str,
    store_code: &str,
    source: Supplier,
    username: &str,
    range: Range,
    account: Account,
) -> Result<(), String> {
    range.validate()?;
    let job = {
        let mut jobs = lock(&JOBS);
        if jobs
            .iter()
            .any(|job| job.running() && job.is_of(tax_code, store_code))
        {
            return Ok(());
        }
        let job = Arc::new(Job::new(
            tax_code,
            store_code,
            source,
            username,
            range,
            Status::Fetching,
        ));
        // Dùng tiếp mã của lượt chờ đăng nhập để web thấy cùng một lượt.
        if let Some(id) = remove_waiting_login(&mut jobs, tax_code, store_code) {
            lock(&job.state).id = id;
        }
        jobs.push_back(job.clone());
        job
    };
    tauri::async_runtime::spawn(async move {
        let hub = web_sync::hub();
        job.save_history();
        job.send(&hub);
        let result = run(&hub, &job, account).await;
        if let Err((code, error)) = result {
            if matches!(code, ErrorCode::LoginExpired) {
                drop_session(&hub, source, &job.tax_code);
            }
            job.update(&hub, |s| {
                s.status = Status::Failed;
                s.error_code = Some(code);
                s.error = Some(short(&error));
            });
        }
    });
    Ok(())
}

/// Tài khoản nhà cung cấp dùng cho một lượt.
enum Account {
    Login(SupplierLogin),
    Direct(EInvoiceConfig),
}

/// Nơi tải hóa đơn, sau khi đã đăng nhập.
enum Source {
    Login(SupplierLogin),
    Direct(Box<direct::Client>),
}

struct Page {
    items: Vec<Value>,
    /// Tổng số nhà cung cấp báo, gồm cả hóa đơn khác loại. None: không báo.
    total: Option<usize>,
    last: bool,
}

/// Kết quả chuyển đổi một hóa đơn của nhà cung cấp.
enum Converted {
    Upload(Value),
    /// Nhà cung cấp trả chung hóa đơn thường và MTT.
    OtherType,
    Skipped,
    Invalid {
        invoice: Value,
        error: String,
    },
}

fn is_login_error(error: &str) -> bool {
    error.starts_with("HTTP 401") || error.starts_with("HTTP 403")
}

impl Source {
    async fn open(account: Account) -> Result<Self, String> {
        Ok(match account {
            Account::Login(login) => Self::Login(login),
            Account::Direct(config) => Self::Direct(Box::new(
                direct::Client::login(config, REQUEST_DELAY_MS).await?,
            )),
        })
    }

    async fn page(&mut self, range: &Range, tax_code: &str, page: usize) -> Result<Page, String> {
        let Range {
            invoice_type,
            from_date,
            to_date,
        } = range;
        let delay = Some(REQUEST_DELAY_MS);
        let items = match self {
            Self::Login(login) => {
                let (host, token) = (&login.host, Some(login.token.as_str()));
                let items = match login.supplier {
                    Supplier::SaveInvoice => {
                        fetch_save_page(
                            host,
                            *invoice_type,
                            from_date,
                            to_date,
                            token,
                            delay,
                            &login.id,
                            page,
                        )
                        .await?
                    }
                    _ => {
                        fetch_m_page(
                            host,
                            *invoice_type,
                            from_date,
                            to_date,
                            token,
                            delay,
                            tax_code,
                            page,
                        )
                        .await?
                    }
                };
                login.accepted();
                items
            }
            Self::Direct(client) => {
                let (items, total) = client
                    .page(from_date, to_date, page, REQUEST_DELAY_MS)
                    .await?;
                return Ok(Page {
                    last: client.is_last(page, total),
                    items,
                    total: Some(total),
                });
            }
        };
        // Không dựa vào số dòng của trang: máy chủ có thể tự giới hạn cỡ trang.
        Ok(Page {
            last: items.is_empty(),
            items,
            total: None,
        })
    }

    /// Token bị từ chối thì xin token mới. False: không xin được.
    async fn renew(&mut self, error: &str) -> Result<bool, String> {
        match self {
            Self::Login(login) if error.starts_with("HTTP 401") => login.renew().await,
            _ => Ok(false),
        }
    }

    /// Hết hạn token thì tự đăng nhập lại, lỗi mạng thì thử lại; bị từ chối vì lý
    /// do khác (4xx) thì báo lỗi ngay.
    async fn page_with_retry(
        &mut self,
        job: &Job,
        range: &Range,
        page: usize,
    ) -> Result<Page, String> {
        let mut waits = FETCH_RETRY_SECONDS.iter();
        loop {
            let result = match self.page(range, &job.tax_code, page).await {
                Err(error) => match self.renew(&error).await {
                    Ok(true) => continue,
                    Ok(false) => Err(error),
                    Err(renew_error) => Err(renew_error),
                },
                page => page,
            };
            match result {
                Err(error) if !error.starts_with("HTTP 4") && !job.cancelled() => {
                    match waits.next() {
                        Some(seconds) => tokio::time::sleep(Duration::from_secs(*seconds)).await,
                        None => return Err(error),
                    }
                }
                result => return result,
            }
        }
    }

    /// Đường tải XML; None: nguồn này không có XML.
    fn xml_url(&self, item: &Value) -> Option<String> {
        let id = |keys: [&str; 2]| {
            let id = keys
                .iter()
                .find_map(|key| item[*key].as_str().filter(|id| !id.is_empty()))?;
            Some(urlencoding::encode(id).into_owned())
        };
        match self {
            Self::Login(login) => Some(match login.supplier {
                Supplier::SaveInvoice => {
                    format!(
                        "{}/api/invoices/{}/download/xml",
                        login.host,
                        id(["_id", "id"])?
                    )
                }
                _ => format!(
                    "{}/api/qlhd-api/invoices/{}/download/invoice.xml",
                    login.host,
                    id(["id", "_id"])?
                ),
            }),
            Self::Direct(_) => None,
        }
    }

    async fn xml(&mut self, url: &str) -> Result<Vec<u8>, String> {
        loop {
            let token = match self {
                Self::Login(login) => login.token.clone(),
                Self::Direct(_) => String::new(),
            };
            let headers = HashMap::from([("apiToken".to_string(), token)]);
            match crate::api::http::get_bytes(url, Some(REQUEST_DELAY_MS), Some(headers)).await {
                Err(error) if self.renew(&error).await? => continue,
                result => return result,
            }
        }
    }

    async fn convert(
        &mut self,
        job: &Job,
        range: &Range,
        mut item: Value,
        xml_errors: &mut u32,
    ) -> Converted {
        let invoice_type = range.invoice_type;
        let name = lock(&job.state).source.invoice_source();
        if let Self::Direct(client) = self {
            return match direct::map_invoice(&item, invoice_type, client.tax_code(&job.tax_code)) {
                Mapped::Invoice(invoice) => finished(invoice, invoice_type, name, None),
                Mapped::OtherType => Converted::OtherType,
                Mapped::Skipped => Converted::Skipped,
                Mapped::Invalid(error) => Converted::Invalid {
                    invoice: json!({ "khhdon": item["inv_invoiceSeries"], "shdon": item["inv_invoiceNumber"] }),
                    error,
                },
            };
        }

        let xml_url = self.xml_url(&item);
        let mut invoice = match self {
            Self::Login(login) if login.supplier == Supplier::SaveInvoice => {
                flatten_save_invoice(&mut item)
            }
            _ => item,
        };
        if is_cash_register(serial(&invoice)) != matches!(invoice_type, 3 | 4) {
            return Converted::OtherType;
        }
        if let Some(map) = invoice.as_object_mut() {
            // Trường riêng của nhà cung cấp, máy chủ hiểu theo nghĩa khác.
            map.remove("invoiceType");
            map.remove("CheckType");
        }
        let mut xml = Vec::new();
        // Danh sách không kèm chi tiết thì bắt buộc phải có XML.
        if let Some(url) = xml_url.filter(|_| *xml_errors < MAX_XML_ERRORS || !has_goods(&invoice))
        {
            match self.xml(&url).await {
                Ok(bytes) if read_xml(&bytes).is_some() => {
                    *xml_errors = 0;
                    xml = bytes;
                }
                result => {
                    *xml_errors += 1;
                    let reason = result
                        .err()
                        .unwrap_or("nội dung không phải XML hóa đơn".into());
                    eprintln!("[supplier-sync] Không tải được XML: {reason}");
                }
            }
        }
        finished(invoice, invoice_type, name, read_xml(&xml))
    }
}

fn finished(invoice: Value, invoice_type: u8, source: &str, xml: Option<&str>) -> Converted {
    let label = json!({ "khhdon": invoice["khhdon"], "shdon": invoice["shdon"] });
    match finish(invoice, invoice_type, source, xml) {
        Ok(invoice) => Converted::Upload(invoice),
        Err(error) => Converted::Invalid {
            invoice: label,
            error,
        },
    }
}

async fn run(hub: &WebSyncHub, job: &Job, account: Account) -> Result<(), (ErrorCode, String)> {
    let direct = matches!(account, Account::Direct(_));
    let range = job.state().range;
    let mut source = Source::open(account).await.map_err(|error| {
        // 5xx hoặc mất mạng không phải do cấu hình sai.
        let network = error.starts_with("HTTP 5") || error.contains("error sending request");
        (
            if network {
                ErrorCode::Fetch
            } else {
                ErrorCode::Config
            },
            error,
        )
    })?;
    let mut pusher = Pusher::new(hub, job, upload_settings);
    let mut seen = HashSet::new();
    let mut xml_errors = 0;
    // Số hóa đơn nhà cung cấp tính vào tổng nhưng không thuộc lượt này.
    let mut dropped = 0;

    for index in 0.. {
        if job.cancelled() {
            break;
        }
        let page = source
            .page_with_retry(job, &range, index)
            .await
            .map_err(|error| {
                let code = match is_login_error(&error) {
                    true if direct => ErrorCode::Config,
                    true => ErrorCode::LoginExpired,
                    false => ErrorCode::Fetch,
                };
                (code, error)
            })?;
        // Máy chủ trả lại trang cũ thì dừng, tránh lặp mãi.
        let items: Vec<Value> = page
            .items
            .into_iter()
            .filter(|item| seen.insert(item.to_string()))
            .collect();
        let last = page.last || items.is_empty();

        for item in items {
            if job.cancelled() {
                break;
            }
            match source.convert(job, &range, item, &mut xml_errors).await {
                Converted::Upload(invoice) => {
                    pusher.pending.push_back(invoice);
                    job.update(hub, |s| s.found += 1);
                }
                Converted::Invalid { invoice, error } => {
                    job.update(hub, |s| s.found += 1);
                    job.add_failure(hub, &invoice, &error, false);
                }
                Converted::OtherType => dropped += 1,
                Converted::Skipped => {
                    dropped += 1;
                    job.update(hub, |s| s.skipped += 1);
                }
            }
            if let Err(error) = pusher.push(false).await {
                pusher.close(Err(error), false);
                return Ok(());
            }
        }
        job.update(hub, |s| {
            s.status = Status::Saving;
            s.total = match page.total {
                _ if last => Some(s.found),
                Some(total) => Some(total.saturating_sub(dropped).max(s.found)),
                None => None,
            };
        });
        if last {
            break;
        }
    }
    let complete = !job.cancelled();
    let result = pusher.push(true).await;
    pusher.close(result, complete);
    Ok(())
}

/// Cỡ lô và khoảng nghỉ khai báo ở Cài đặt, dùng chung với luồng cơ quan thuế.
async fn upload_settings() -> (usize, u64) {
    let settings = match database() {
        Some(db) => run_blocking(move || db.load_sync_settings().map_err(|e| e.to_string()))
            .await
            .unwrap_or_default(),
        None => SyncSettings::default(),
    };
    (
        settings.upload_batch_size.max(1) as usize,
        settings.upload_delay_ms,
    )
}

/// Thử mỗi giây cho tới khi được, hết giờ hoặc người dùng dừng.
async fn wait_for<T>(job: &Job, seconds: u32, mut attempt: impl FnMut() -> Option<T>) -> Option<T> {
    for _ in 0..seconds {
        if job.cancelled() {
            return None;
        }
        if let Some(value) = attempt() {
            return Some(value);
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    None
}

enum SendError {
    /// Web nhận được nhưng không lưu được.
    Rejected(String),
    /// Chưa tới được web, hoặc web không gọi được máy chủ.
    Unreachable(String),
}

/// Lỗi mạng giữa trang web và máy chủ (thông báo của axios), không do hóa đơn.
fn is_network_error(error: &str) -> bool {
    error.starts_with("Network Error") || error.starts_with("timeout of")
}

/// Gửi hóa đơn sang web theo lô.
struct Pusher<'a, F> {
    hub: &'a WebSyncHub,
    job: &'a Job,
    settings: F,
    pending: VecDeque<Value>,
    /// Đã gửi một lô: nghỉ trước lô sau.
    started: bool,
    /// Số hóa đơn bị web từ chối liên tiếp.
    rejected: usize,
}

impl Job {
    fn take_unsaved(&self) -> Vec<Value> {
        let mut state = lock(&self.state);
        if state.retryable == 0 {
            return Vec::new();
        }
        let Unsaved {
            mut rejected,
            unsent,
        } = std::mem::take(&mut *lock(&self.unsaved));
        state.failed -= rejected.len();
        state.failures.retain(|failure| !failure.retry);
        state.retryable = 0;
        state.error_code = None;
        state.error = None;
        state.finished_at = None;
        self.cancel.store(false, Ordering::Relaxed);
        rejected.extend(unsent);
        rejected
    }
}

impl<'a, F, S> Pusher<'a, F>
where
    F: Fn() -> S,
    S: Future<Output = (usize, u64)>,
{
    fn new(hub: &'a WebSyncHub, job: &'a Job, settings: F) -> Self {
        Self {
            hub,
            job,
            settings,
            pending: VecDeque::new(),
            started: false,
            rejected: 0,
        }
    }

    /// Gửi các lô đã đủ; `all`: gửi cả phần còn lại. Err: phải dừng cả lượt.
    async fn push(&mut self, all: bool) -> Result<(), String> {
        while !self.pending.is_empty() && !self.job.cancelled() {
            // Đọc lại trước mỗi lô để đổi cấu hình giữa chừng vẫn có hiệu lực.
            let (batch_size, delay_ms) = (self.settings)().await;
            if !all && self.pending.len() < batch_size {
                break;
            }
            if self.started {
                self.rest(delay_ms).await;
            }
            self.started = true;
            self.job.update(self.hub, |s| {
                s.status = Status::Saving;
                s.batch_size = Some(batch_size);
            });
            let size = batch_size.min(self.pending.len());
            let batch = self.pending.drain(..size).collect();
            self.push_batch(batch).await?;
        }
        Ok(())
    }

    /// Chia nhỏ khoảng nghỉ để bấm Dừng có tác dụng ngay.
    async fn rest(&self, mut left: u64) {
        while left > 0 && !self.job.cancelled() {
            let step = left.min(200);
            tokio::time::sleep(Duration::from_millis(step)).await;
            left -= step;
        }
    }

    /// Lô bị từ chối thì chia đôi để tìm đúng hóa đơn lỗi, phần còn lại vẫn lưu.
    async fn push_batch(&mut self, batch: Vec<Value>) -> Result<(), String> {
        let mut parts = vec![batch];
        let mut send_errors = 0;
        while let Some(mut part) = parts.pop() {
            let stop = match self.send(&part).await {
                Ok(()) => {
                    (self.rejected, send_errors) = (0, 0);
                    self.job.update(self.hub, |s| s.saved += part.len());
                    continue;
                }
                Err(_) if self.job.cancelled() => {
                    parts.push(part);
                    Ok(())
                }
                Err(SendError::Rejected(_)) if part.len() > 1 => {
                    let right = part.split_off(part.len() / 2);
                    parts.extend([right, part]);
                    continue;
                }
                Err(SendError::Rejected(error)) => {
                    self.rejected += 1;
                    self.job.add_failure(self.hub, &part[0], &error, true);
                    lock(&self.job.unsaved).rejected.append(&mut part);
                    if self.rejected < MAX_REJECTED {
                        continue;
                    }
                    Err(error)
                }
                Err(SendError::Unreachable(error)) => {
                    parts.push(part);
                    send_errors += 1;
                    if send_errors < MAX_SEND_ERRORS {
                        continue;
                    }
                    Err(error)
                }
            };
            // Dừng: trả phần chưa gửi về đầu hàng chờ, đúng thứ tự.
            for invoice in parts.into_iter().flat_map(|part| part.into_iter().rev()) {
                self.pending.push_front(invoice);
            }
            return stop;
        }
        self.job.update(self.hub, |s| s.batches += 1);
        Ok(())
    }

    /// Chờ web đang mở và chờ tới lượt, gửi, đợi web báo đã lưu.
    async fn send(&self, invoices: &[Value]) -> Result<(), SendError> {
        let Self { hub, job, .. } = self;
        let find_tab = || hub.find_tab(&job.tax_code, &job.store_code);
        let closed = || SendError::Unreachable("Trang web vaShop đã đóng".into());
        if find_tab().is_none() {
            job.set_status(hub, Status::WaitingWeb);
            wait_for(job, WAIT_WEB_SECONDS, find_tab)
                .await
                .ok_or_else(closed)?;
            job.set_status(hub, Status::Saving);
        }
        let lease = hub.next_id();
        wait_for(job, WAIT_TURN_SECONDS, || {
            hub.begin_manual(lease, &job.tax_code).then_some(())
        })
        .await
        .ok_or_else(|| SendError::Unreachable("Mã số thuế đang được đồng bộ ở nơi khác".into()))?;
        let result = match find_tab() {
            Some(tab) => hub
                .save_to(tab, &json!({ "data": invoices }))
                .await
                .map_err(|error| match error.downcast::<SaveRejected>() {
                    Ok(SaveRejected(error)) if !is_network_error(&error) => {
                        SendError::Rejected(error)
                    }
                    Ok(SaveRejected(error)) => SendError::Unreachable(error),
                    Err(error) => SendError::Unreachable(error.to_string()),
                }),
            None => Err(closed()),
        };
        hub.end_manual(lease, &job.tax_code);
        result
    }

    /// Kết thúc lượt. `complete`: đã tải hết hóa đơn; chưa thì phải đồng bộ lại
    /// từ đầu, gửi lại phần lỗi sẽ làm tưởng là đã đủ.
    fn close(self, result: Result<(), String>, complete: bool) {
        let unsent = self.pending.len();
        let stopped = self.job.cancelled() && (unsent > 0 || !complete);
        let retryable = {
            let mut unsaved = lock(&self.job.unsaved);
            if complete {
                unsaved.unsent.extend(self.pending);
                unsaved.rejected.len() + unsaved.unsent.len()
            } else {
                *unsaved = Unsaved::default();
                0
            }
        };
        self.job.update(self.hub, |s| {
            s.retryable = retryable;
            s.status = match &result {
                Err(_) => Status::Failed,
                Ok(()) if stopped => Status::Cancelled,
                Ok(()) if s.failed > 0 => Status::Partial,
                Ok(()) => Status::Done,
            };
            if let Err(error) = result {
                s.error_code = Some(ErrorCode::Save);
                s.error = Some(short(&error));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    const TAX: &str = "0101234567";

    fn job() -> Job {
        let range = Range {
            invoice_type: 1,
            from_date: "2026-12-01".into(),
            to_date: "2026-12-25".into(),
        };
        Job::new(TAX, "shop01", Supplier::MSmi, "u", range, Status::Fetching)
    }

    fn invoices(count: usize) -> Vec<Value> {
        (0..count)
            .map(|i| json!({ "khhdon": "C26TAA", "shdon": i }))
            .collect()
    }

    async fn push(hub: &WebSyncHub, job: &Job, invoices: Vec<Value>, batch: usize, delay: u64) {
        let mut pusher = Pusher::new(hub, job, || async move { (batch, delay) });
        pusher.pending.extend(invoices);
        let result = pusher.push(true).await;
        pusher.close(result, true);
    }

    /// Đóng vai web: trả lời từng lô, trả về số các hóa đơn mỗi lô và tin cuối.
    async fn web(
        hub: &WebSyncHub,
        id: u64,
        rx: &mut mpsc::UnboundedReceiver<String>,
        reply: impl Fn(&[u64]) -> Result<(), String>,
    ) -> (Vec<Vec<u64>>, Value) {
        let mut parts = Vec::new();
        loop {
            let message: Value = serde_json::from_str(&rx.recv().await.unwrap()).unwrap();
            if message["type"] == "saveInvoices" {
                assert!(
                    !hub.begin_manual(999, TAX),
                    "nơi khác không được gửi cùng lúc"
                );
                let data = message["payload"]["data"].as_array().unwrap();
                let numbers: Vec<u64> = data.iter().map(|i| i["shdon"].as_u64().unwrap()).collect();
                hub.resolve_save(id, message["id"].as_u64().unwrap(), reply(&numbers));
                parts.push(numbers);
            } else if !message["data"]["finishedAt"].is_null() {
                return (parts, message["data"].clone());
            }
        }
    }

    fn connect(hub: &WebSyncHub) -> (u64, mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (hub.connect(TAX, "SHOP01", None, "https://web.vashop.vn", tx), rx)
    }

    #[test]
    fn checks_request_from_web() {
        let request = |patch: Value| {
            let mut data = json!({
                "source": "M-SMI", "username": "u", "invoiceType": 1,
                "fromDate": "2026-12-01", "toDate": "2026-12-25"
            });
            data.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            serde_json::from_value::<OpenRequest>(data)
                .map_err(|e| e.to_string())
                .and_then(|r| r.validate().map(|_| r))
        };
        assert!(request(json!({})).unwrap().supported());
        let config = json!({ "url": "https://x.minvoice.app/api", "username": "u", "password": "p", "token": "" });
        let direct = |kind: u8| json!({ "source": "M-INVOICE", "username": "", "invoiceType": kind, "config": config });
        assert!(request(direct(2)).unwrap().supported() && request(direct(4)).is_ok());
        for bad in [
            direct(1),
            json!({ "source": "TCT" }),
            json!({ "source": "M-INVOICE", "invoiceType": 2 }),
            json!({ "username": " " }),
            json!({ "invoiceType": 5 }),
            json!({ "fromDate": "01/12/2026" }),
            json!({ "fromDate": "2026-12-26" }),
        ] {
            assert!(request(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn shows_only_error_code_of_html_pages() {
        let page = "<!DOCTYPE html>\n<html lang=\"en\"><body><pre>Cannot POST /Account/Login</pre></body></html>";
        assert_eq!(
            short(&format!("HTTP 404 Not Found: {page}")),
            "HTTP 404 Not Found"
        );
        assert_eq!(short(page), "Máy chủ trả về trang lỗi");
        assert_eq!(
            short("Số lượng < 0: không hợp lệ"),
            "Số lượng < 0: không hợp lệ"
        );
        assert_eq!(short(&"đ".repeat(400)).chars().count(), 300);
    }

    #[test]
    fn tells_web_about_login_session() {
        let hub = WebSyncHub::default();
        let (_, mut rx) = connect(&hub);
        let mut last = || {
            let mut data = None;
            while let Ok(text) = rx.try_recv() {
                let message: Value = serde_json::from_str(&text).unwrap();
                if message["type"] == "supplierSession" {
                    data = Some(message["data"].clone());
                }
            }
            data
        };
        let session = |tax_code: &str| {
            Some(Session {
                source: Supplier::MSmi,
                tax_code: tax_code.into(),
                username: "u".into(),
            })
        };

        set_session(&hub, session(TAX));
        assert_eq!(last(), Some(json!({ "source": "M-SMI", "username": "u" })));
        assert!(has_session(Supplier::MSmi, TAX, "u") && !has_session(Supplier::MSmi, TAX, "khac"));

        // Phiên của nguồn khác bị từ chối thì không ảnh hưởng.
        drop_session(&hub, Supplier::SaveInvoice, TAX);
        assert_eq!(last(), None);
        drop_session(&hub, Supplier::MSmi, TAX);
        assert_eq!(last(), Some(Value::Null));

        // Đăng nhập cho mã số thuế khác thì phiên của trang này hết, không lộ tài khoản kia.
        set_session(&hub, session(TAX));
        set_session(&hub, session("0999999999"));
        logout(TAX);
        assert!(
            current_session().is_some(),
            "không đăng xuất của mã số thuế khác"
        );
        assert_eq!(last(), Some(Value::Null));
        logout("0999999999");
        assert!(current_session().is_none());
        set_session(&hub, None);

        let login = |source: &str, username: &str| {
            serde_json::from_value::<LoginRequest>(
                json!({ "source": source, "username": username }),
            )
            .unwrap()
            .validate()
        };
        assert!(login("SAVE-INVOICE", "u").is_ok());
        assert!(login("M-INVOICE", "u").is_err() && login("M-SMI", " ").is_err());
    }

    #[test]
    fn reads_request_from_login_page() {
        let data = json!({
            "source": "SAVE-INVOICE", "taxCode": TAX, "storeCode": "s", "invoiceType": 1,
            "fromDate": "2026-12-01", "toDate": "2026-12-25", "token": "t", "idAccount": "a"
        });
        let request: StartRequest = serde_json::from_value(data).unwrap();
        assert_eq!(
            (request.token.as_str(), request.id_account.as_str()),
            ("t", "a")
        );
    }

    #[test]
    fn keeps_recent_history_of_each_provider() {
        let add = |source: Supplier, status: Status| {
            let job = job();
            let mut state = lock(&job.state);
            state.source = source;
            state.status = status;
            drop(state);
            Arc::new(job)
        };
        let running = add(Supplier::MSmi, Status::Saving);
        let save = add(Supplier::SaveInvoice, Status::Done);
        let mut jobs = VecDeque::from([running.clone(), save.clone()]);
        // Hai nguồn của M-Invoice tính chung, không đẩy mất lượt của SaveInvoice.
        for source in [
            Supplier::MSmi,
            Supplier::MInvoice,
            Supplier::MSmi,
            Supplier::MInvoice,
        ] {
            jobs.push_back(add(source, Status::Done));
        }
        let newest: Vec<u64> = jobs.iter().skip(4).map(|j| j.state().id).collect();
        trim_jobs(&mut jobs, 2);
        let ids: Vec<u64> = jobs.iter().map(|j| j.state().id).collect();
        assert_eq!(
            ids,
            [vec![running.state().id, save.state().id], newest].concat()
        );
        assert!(running.is_of(TAX, " SHOP01 ") && !running.is_of(TAX, "shop02"));

        // Ghi ra và đọc lại sau khi khởi động: lượt dở thành đã dừng.
        let saved = serde_json::to_string(&running.view()).unwrap();
        let restored = Job::restore(serde_json::from_str(&saved).unwrap());
        assert_eq!(
            (restored.state().id, restored.status()),
            (running.state().id, Status::Cancelled)
        );
    }

    #[tokio::test]
    async fn converts_supplier_invoices() {
        let job = job();
        let mut source = Source::Login(SupplierLogin::new(
            Supplier::SaveInvoice,
            TAX,
            "u",
            String::new(),
            "t".into(),
            "a".into(),
        ));
        let range = |invoice_type| Range {
            invoice_type,
            ..job.state().range
        };
        // Không có mã nên không tải XML.
        let item = json!({
            "keys": { "khhdon": "C26MAA", "shdon": 7 },
            "data": { "hdhhdvu": [{}], "invoiceType": "x" }
        });
        let Converted::Upload(got) = source.convert(&job, &range(3), item.clone(), &mut 0).await
        else {
            panic!("phải gửi được")
        };
        assert_eq!((&got["outOrIn"], got.get("invoiceType")), (&json!(3), None));
        assert!(matches!(
            source.convert(&job, &range(1), item, &mut 0).await,
            Converted::OtherType
        ));
        let empty = json!({ "keys": { "khhdon": "C26TAA", "shdon": 7 } });
        assert!(matches!(
            source.convert(&job, &range(1), empty, &mut 0).await,
            Converted::Invalid { .. }
        ));
    }

    #[tokio::test]
    async fn isolates_the_rejected_invoice_then_sends_it_again() {
        let hub = WebSyncHub::default();
        let (id, mut rx) = connect(&hub);
        let job = job();
        let (_, (parts, last)) = tokio::join!(
            push(&hub, &job, invoices(6), 4, 0),
            web(&hub, id, &mut rx, |part| if part.contains(&1) {
                Err("trùng".into())
            } else {
                Ok(())
            }),
        );
        assert_eq!(
            parts,
            [
                vec![0, 1, 2, 3],
                vec![0, 1],
                vec![0],
                vec![1],
                vec![2, 3],
                vec![4, 5]
            ]
        );
        assert_eq!(
            (&last["status"], &last["saved"], &last["failed"]),
            (&json!("partial"), &json!(5), &json!(1))
        );
        assert_eq!(
            last["failures"],
            json!([{ "serial": "C26TAA", "number": "1", "error": "trùng", "retry": true }])
        );
        assert_eq!(
            (&last["batches"], &last["retryable"]),
            (&json!(2), &json!(1))
        );
        assert!(hub.begin_manual(999, TAX), "phải trả lại quyền");
        hub.end_manual(999, TAX);

        let again = job.take_unsaved();
        assert_eq!(again.len(), 1);
        let (_, (_, last)) = tokio::join!(
            push(&hub, &job, again, 4, 0),
            web(&hub, id, &mut rx, |_| Ok(())),
        );
        assert_eq!(
            (&last["status"], &last["saved"], &last["failed"]),
            (&json!("done"), &json!(6), &json!(0))
        );
        assert_eq!(
            (&last["failures"], &last["retryable"]),
            (&json!([]), &json!(0))
        );
    }

    #[tokio::test]
    async fn stops_when_web_rejects_everything_or_is_offline() {
        let hub = WebSyncHub::default();
        let (id, mut rx) = connect(&hub);
        let rejected = job();
        let (_, (_, last)) = tokio::join!(
            push(&hub, &rejected, invoices(20), 4, 0),
            web(&hub, id, &mut rx, |_| Err("403".into())),
        );
        assert_eq!(
            (&last["status"], &last["errorCode"]),
            (&json!("failed"), &json!("SAVE"))
        );
        assert_eq!(
            (&last["failed"], &last["retryable"]),
            (&json!(MAX_REJECTED), &json!(20))
        );
        let mut again: Vec<u64> = rejected
            .take_unsaved()
            .iter()
            .map(|i| i["shdon"].as_u64().unwrap())
            .collect();
        again.sort();
        assert_eq!(
            again,
            (0..20).collect::<Vec<_>>(),
            "không được mất hóa đơn nào"
        );

        let offline = job();
        let (_, (parts, last)) = tokio::join!(
            push(&hub, &offline, invoices(4), 4, 0),
            web(&hub, id, &mut rx, |_| Err("Network Error".into())),
        );
        assert_eq!(
            (parts.len(), &last["failed"], &last["retryable"]),
            (MAX_SEND_ERRORS, &json!(0), &json!(4))
        );
    }

    #[tokio::test]
    async fn stops_when_cancelled() {
        let hub = WebSyncHub::default();
        let (id, mut rx) = connect(&hub);
        let job = job();
        let (_, (parts, last)) = tokio::join!(
            push(&hub, &job, invoices(9), 1, 60_000),
            web(&hub, id, &mut rx, |_| {
                job.cancel.store(true, Ordering::Relaxed);
                Ok(())
            }),
        );
        assert_eq!(
            (parts.len(), &last["status"], &last["saved"]),
            (1, &json!("cancelled"), &json!(1))
        );
        assert_eq!(last["retryable"], 8);
    }

    #[tokio::test]
    async fn waits_for_the_web_page_to_open() {
        let hub = WebSyncHub::default();
        let job = job();
        let (_, last) = tokio::join!(push(&hub, &job, invoices(2), 2, 0), async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(job.status(), Status::WaitingWeb);
            let (id, mut rx) = connect(&hub);
            web(&hub, id, &mut rx, |_| Ok(())).await.1
        });
        assert_eq!(
            (&last["status"], &last["saved"]),
            (&json!("done"), &json!(2))
        );
    }

    /// Máy chủ M-Invoice giả: 30 hóa đơn, phiên đăng nhập đầu hết hạn ở trang 2.
    async fn fake_m_invoice() -> String {
        use axum::{http::HeaderMap, http::StatusCode, routing::post, Json, Router};
        static LOGINS: AtomicU64 = AtomicU64::new(0);
        let login = |Json(body): Json<Value>| async move {
            assert_eq!(body, json!({ "userName": "u", "password": "p" }));
            Json(json!({ "token": format!("t{}", LOGINS.fetch_add(1, Ordering::SeqCst)) }))
        };
        let invoices = |headers: HeaderMap, Json(body): Json<Value>| async move {
            let start = body["start"].as_u64().unwrap();
            if start > 0 && headers["authorization"] == "Bear t0" {
                return Err(StatusCode::UNAUTHORIZED);
            }
            let data: Vec<Value> = (start..30)
                .take(body["count"].as_u64().unwrap() as usize)
                .map(|i| {
                    json!({
                        "inv_invoiceAuth_id": uuid::Uuid::from_u128(i as u128 + 1).to_string(),
                        // Hóa đơn 0 chưa ký, hóa đơn 1 là MTT, hóa đơn 2 thiếu chi tiết.
                        "is_success": if i == 0 { "0" } else { "1" },
                        "inv_invoiceSeries": if i == 1 { "1C26MAA" } else { "1C26TAA" },
                        "inv_invoiceNumber": i, "inv_invoiceIssuedDate": "2026-12-20T00:00:00",
                        "details": if i == 2 { json!([]) } else { json!([{ "ma_thue": "10" }]) },
                    })
                })
                .collect();
            Ok(Json(json!({ "data": data, "total": 30 })))
        };
        let app = Router::new()
            .route("/api/Account/Login", post(login))
            .route("/api/InvoiceApi78/GetInvoices", post(invoices));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{address}/api/")
    }

    #[tokio::test]
    async fn receives_e_invoices_from_m_invoice() {
        let config = json!({ "url": fake_m_invoice().await, "username": "u", "password": "p" });
        let hub = WebSyncHub::default();
        let (id, mut rx) = connect(&hub);
        let job = job();
        lock(&job.state).range.invoice_type = 2;
        let account = Account::Direct(serde_json::from_value(config).unwrap());
        let (result, (parts, last)) =
            tokio::join!(run(&hub, &job, account), web(&hub, id, &mut rx, |_| Ok(())));
        assert!(result.is_ok());
        assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [20, 7]);
        assert_eq!(
            (&last["status"], &last["total"], &last["found"]),
            (&json!("partial"), &json!(28), &json!(28))
        );
        assert_eq!(
            (&last["saved"], &last["failed"], &last["skipped"]),
            (&json!(27), &json!(1), &json!(1))
        );
        assert_eq!(
            (&last["failures"][0]["number"], &last["retryable"]),
            (&json!("2"), &json!(0))
        );
    }

    /// Máy chủ giả: chỉ nhận token `t<số lần đăng nhập>` khi `accept`.
    async fn login_server(accept: bool, login_status: u16) -> (String, Arc<AtomicU64>) {
        use axum::{
            extract::Query,
            http::{HeaderMap, StatusCode},
            routing::{get, post},
            Json, Router,
        };
        let logins = Arc::new(AtomicU64::new(0));
        let status = StatusCode::from_u16(login_status).unwrap();
        let count = logins.clone();
        let log_in = move |Json(body): Json<Value>| async move {
            assert_eq!(
                body,
                json!({ "taxCode": TAX, "username": "u", "password": "p" })
            );
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            (
                status,
                Json(json!({ "_id": "user", "token": format!("t{n}") })),
            )
        };
        let count = logins.clone();
        let tokens = move || async move {
            let token = format!("t{}", count.load(Ordering::SeqCst));
            Json(
                json!({ "items": [{ "user": "khac", "token": "x" }, { "user": "user", "token": token }] }),
            )
        };
        let count = logins.clone();
        let list = move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| async move {
            let n = count.load(Ordering::SeqCst);
            if !accept || n == 0 || headers["apitoken"] != format!("t{n}").as_str() {
                return Err(StatusCode::UNAUTHORIZED);
            }
            let first = query.get("page").is_some_and(|p| p == "1")
                || query
                    .get("lazyLoadEvent")
                    .is_some_and(|e| e.contains("\"page\":0"));
            let items = if first {
                json!([{ "shdon": 1 }])
            } else {
                json!([])
            };
            Ok(Json(json!({ "listInvoice": items, "items": items })))
        };
        let accounts = || async { Json(json!({ "items": [{ "username": TAX, "_id": "acc" }] })) };
        let app = Router::new()
            .route("/api/users/login", post(log_in.clone()))
            .route("/api/users/api-token", post(log_in))
            .route("/api/users/api_tokens", get(tokens))
            .route("/api/external_accounts", get(accounts))
            .route("/api/qlhd-api/invoices", get(list.clone()))
            .route("/api/invoices/account/acc/type/purchase", get(list));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{address}"), logins)
    }

    #[tokio::test]
    async fn rejected_token_is_renewed_once_with_the_saved_password() {
        let open = |supplier, password: &str, host: &str| {
            let origin = format!("cu-{host}");
            let mut login =
                SupplierLogin::new(supplier, TAX, "u", password.into(), origin, "acc".into());
            login.host = host.into();
            Source::Login(login)
        };
        let range = job().state().range;
        for supplier in [Supplier::MSmi, Supplier::SaveInvoice] {
            let (host, logins) = login_server(true, 200).await;
            let mut source = open(supplier, "p", &host);
            let page = source.page_with_retry(&job(), &range, 0).await.unwrap();
            assert_eq!(page.items.len(), 1);
            assert!(
                source
                    .page_with_retry(&job(), &range, 1)
                    .await
                    .unwrap()
                    .last
            );
            assert_eq!(logins.load(Ordering::SeqCst), 1);

            // Không lưu mật khẩu: báo 401 như cũ, không đăng nhập.
            let (host, logins) = login_server(true, 200).await;
            let error = open(supplier, "", &host)
                .page_with_retry(&job(), &range, 0)
                .await
                .err()
                .unwrap();
            assert!(is_login_error(&error) && logins.load(Ordering::SeqCst) == 0);

            // Token mới vẫn bị từ chối, hoặc sai mật khẩu: chỉ thử đúng một lần.
            for (accept, status) in [(false, 200), (true, 400)] {
                let (host, logins) = login_server(accept, status).await;
                let error = open(supplier, "p", &host)
                    .page_with_retry(&job(), &range, 0)
                    .await
                    .err()
                    .unwrap();
                assert!(is_login_error(&error), "{error}");
                assert_eq!(logins.load(Ordering::SeqCst), 1);
            }
        }
    }
}
