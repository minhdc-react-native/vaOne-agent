use crate::auth::VaOnlineOrgUnit;
use crate::db::invoice_database::{invoice_date_vietnam, InvoiceDatabase};
use crate::global_request_queue::{GlobalRequestQueue, SlowedTaxCode};
use crate::models::{InvoiceTask, InvoiceUpload, TaskProgress, TaskStatus};
use crate::settings::{wait_setting, SyncSettings};
use crate::{
    auth::{get_current_year, ApplicationLoginResponse, LoginResponse, TaxAuthService, TypeApp},
    database::Database,
    error::TaxSyncError,
    models::{SyncRequest, TaxAccount},
    sync::{SyncObserver, TaxSyncService},
    SecretStore,
};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Utc};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::{watch, Notify};
use tokio_util::sync::CancellationToken;

const TOKEN_LIFETIME_HOURS: i64 = 24;
/// Số hóa đơn thiếu chi tiết xử lý mỗi lượt cho từng loại hóa đơn.
const DETAIL_BATCH_SIZE: u32 = 100;
/// Máy chủ từ chối cả token vừa cấp thì xin lại cũng vô ích; giãn ra để không
/// đăng nhập liên tục khiến tài khoản bị khóa.
const TOKEN_RENEW_INTERVAL: Duration = Duration::from_secs(10 * 60);

fn parse_invoice_types(raw: &str) -> Result<Vec<u8>> {
    let types: Vec<u8> = serde_json::from_str(raw)?;

    if types.iter().any(|t| !(1..=4).contains(t)) {
        return Err(anyhow!("invoice_type chỉ chấp nhận các giá trị 1, 2, 3, 4"));
    }

    let mut unique = HashSet::new();

    Ok(types.into_iter().filter(|t| unique.insert(*t)).collect())
}

/// Ngày hiện tại theo giờ Việt Nam (UTC+7, không có giờ mùa hè).
/// Tính cục bộ, không gọi API ngoài; giữ async/Result để tương thích với nơi gọi.
pub async fn vietnam_today() -> Result<NaiveDate> {
    Ok((Utc::now() + ChronoDuration::hours(7)).date_naive())
}

async fn vietnam_yesterday() -> Result<NaiveDate> {
    vietnam_today()
        .await?
        .pred_opt()
        .ok_or_else(|| anyhow!("Không xác định được ngày hôm qua"))
}

/// Đọc mật khẩu từ macOS Keychain.
///
/// Ứng dụng Tauri cần triển khai trait này bằng Keychain thực tế.
/// Không lưu mật khẩu dạng plaintext trong SQLite.
pub trait PasswordProvider: Send + Sync {
    fn get_password(&self, password_key: &str) -> Result<String>;
}

/// Giải captcha SVG lấy từ cơ quan thuế.
pub trait CaptchaSolver: Send + Sync {
    fn solve(&self, svg: &str) -> std::result::Result<String, String>;
}

/// Đường lưu hóa đơn qua trang web vaShop đang mở trên máy này.
#[async_trait]
pub trait WebUploader: Send + Sync {
    /// Giữ quyền đẩy hóa đơn của một MST. Trả false khi người dùng đang tự
    /// đồng bộ MST đó trên web, để hai bên không gửi trùng hóa đơn.
    fn try_begin(&self, tax_code: &str) -> bool;
    fn finish(&self, tax_code: &str);
    /// Có trang web đúng MST, đúng cửa hàng đang mở hay không.
    fn is_ready(&self, account: &TaxAccount) -> bool;
    /// Gửi một lô sang web và chờ web báo đã lưu xong.
    async fn save(&self, account: &TaxAccount, payload: &Value) -> Result<()>;
}

/// Trả lại quyền đẩy hóa đơn khi xong, kể cả khi thoát giữa chừng.
struct UploadLease<'a> {
    web: &'a dyn WebUploader,
    tax_code: &'a str,
}

impl Drop for UploadLease<'_> {
    fn drop(&mut self) {
        self.web.finish(self.tax_code);
    }
}

/// Nơi nhận hóa đơn của một lượt đẩy.
enum UploadTarget<'a> {
    App {
        token: ApplicationLoginResponse,
        type_app: TypeApp,
    },
    Web {
        web: &'a dyn WebUploader,
        account: &'a TaxAccount,
    },
}

/// Dữ liệu gửi cho API nhập hóa đơn: bổ sung outOrIn và XML vào từng hóa đơn.
/// Dùng chung cho mọi đường đồng bộ để dữ liệu lưu ở ứng dụng luôn như nhau.
pub fn upload_payload(batch: &[InvoiceUpload]) -> Value {
    let datas: Vec<Value> = batch
        .iter()
        .map(|item| {
            let mut invoice = item.invoice.clone();

            if let Value::Object(ref mut map) = invoice {
                map.insert("outOrIn".to_string(), Value::from(item.invoice_type));
                map.insert(
                    "xml".to_string(),
                    match &item.xml_data {
                        Some(xml) => Value::String(STANDARD.encode(xml.as_bytes())),
                        None => Value::Null,
                    },
                );
            }

            invoice
        })
        .collect();

    json!({ "data": datas })
}

#[derive(Clone)]
pub struct TaxSyncWorkerConfig {
    /// Các loại hóa đơn cần đồng bộ: 1, 2, 3, 4.
    pub invoice_types: Vec<u8>,

    /// Tốc độ đồng bộ ban đầu; đổi khi đang chạy bằng `update_settings`.
    pub settings: SyncSettings,
}

impl TaxSyncWorkerConfig {
    pub fn new(settings: SyncSettings) -> Self {
        Self {
            invoice_types: vec![1, 2, 3, 4],
            settings,
        }
    }
}

/// MST bị giảm tốc chạy ở luồng riêng để không bắt MST khác phải chờ,
/// vì mỗi luồng xử lý các tài khoản lần lượt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    Normal,
    Slowed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Job {
    List,
    Detail,
}

/// Token cơ quan thuế hoặc token ứng dụng nhận hóa đơn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum TokenKind {
    Tax,
    App,
}

type BusyJobs = Mutex<HashSet<(Job, String)>>;

/// Giữ quyền xử lý một MST; tự trả lại khi xong.
struct JobClaim<'a> {
    busy: &'a BusyJobs,
    key: (Job, String),
}

impl Drop for JobClaim<'_> {
    fn drop(&mut self) {
        self.busy
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

pub struct TaxSyncWorker {
    db: Database,
    invoice_db_dir: PathBuf,
    auth: TaxAuthService,
    captcha_solver: Arc<dyn CaptchaSolver>,
    observer: Arc<dyn SyncObserver>,
    settings: watch::Sender<SyncSettings>,
    upload_notify: Arc<Notify>,
    update_notify: Arc<Notify>,
    request_queue: Arc<GlobalRequestQueue>,
    busy_jobs: BusyJobs,
    /// Lần gần nhất bỏ token vì bị từ chối (HTTP 401).
    renewals: Mutex<HashMap<(TokenKind, String), Instant>>,
    web_uploader: Option<Arc<dyn WebUploader>>,
}

impl TaxSyncWorker {
    pub fn new(
        db: Database,
        invoice_db_dir: PathBuf,
        captcha_solver: Arc<dyn CaptchaSolver>,
        observer: Arc<dyn SyncObserver>,
        config: TaxSyncWorkerConfig,
    ) -> Result<Self> {
        if config.invoice_types.is_empty()
            || config.invoice_types.iter().any(|t| !(1..=4).contains(t))
        {
            return Err(anyhow!(
                "invoice_types chỉ chấp nhận các giá trị 1, 2, 3, 4"
            ));
        }

        let auth = TaxAuthService::new()?;
        let (settings, settings_receiver) = watch::channel(config.settings.clamped());

        Ok(Self {
            db,
            invoice_db_dir,
            auth,
            captcha_solver,
            observer,
            settings,
            upload_notify: Arc::new(Notify::new()),
            update_notify: Arc::new(Notify::new()),
            request_queue: GlobalRequestQueue::new(settings_receiver),
            busy_jobs: Default::default(),
            renewals: Default::default(),
            web_uploader: None,
        })
    }

    /// Ưu tiên lưu hóa đơn qua trang web vaShop khi trang đang mở.
    pub fn with_web_uploader(mut self, web_uploader: Arc<dyn WebUploader>) -> Self {
        self.web_uploader = Some(web_uploader);
        self
    }

    pub fn settings(&self) -> SyncSettings {
        self.settings.borrow().clone()
    }

    /// Các MST đang bị gọi chậm lại do vừa bị cơ quan thuế chặn.
    pub fn slowed_tax_codes(&self) -> Vec<SlowedTaxCode> {
        self.request_queue.slowed_tax_codes()
    }

    fn in_lane(&self, lane: Lane, tax_code: &str) -> bool {
        self.request_queue.is_slowed(tax_code) == (lane == Lane::Slowed)
    }

    /// Nhận xử lý một MST. Trả None nếu MST thuộc luồng khác, đang bị tạm
    /// dừng, hoặc luồng kia chưa làm xong (MST vừa đổi luồng).
    async fn claim(&self, lane: Lane, job: Job, tax_code: &str) -> Option<JobClaim<'_>> {
        if !self.in_lane(lane, tax_code)
            || self
                .request_queue
                .tax_code_cooldown_remaining(tax_code)
                .await
                .is_some()
        {
            return None;
        }

        let key = (job, tax_code.to_string());
        let inserted = self
            .busy_jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone());

        inserted.then(|| JobClaim {
            busy: &self.busy_jobs,
            key,
        })
    }

    /// Áp dụng cấu hình mới ngay, không cần khởi động lại worker.
    pub fn update_settings(&self, settings: SyncSettings) {
        self.settings.send_replace(settings.clamped());
    }

    pub fn notify_upload(&self) {
        self.upload_notify.notify_one();
    }

    pub fn notify_update(&self) {
        self.update_notify.notify_one();
    }

    pub async fn run_workers(&self, cancel: CancellationToken) {
        tokio::join!(
            self.run(Lane::Normal, cancel.clone()),
            self.run(Lane::Slowed, cancel.clone()),
            self.run_upload(cancel.clone()),
            self.run_update(Lane::Normal, cancel.clone()),
            self.run_update(Lane::Slowed, cancel.clone()),
        );
    }

    async fn run(&self, lane: Lane, cancel: CancellationToken) {
        loop {
            if cancel.is_cancelled() {
                break;
            }
            println!("[tax-sync] RUN_ONCE {lane:?}");

            if let Err(error) = self.run_once(lane, cancel.clone()).await {
                eprintln!("[tax-sync] Worker iteration failed: {error:#}");
            }

            if cancel.is_cancelled() {
                break;
            }

            // self.run_update(cancel.clone()).await;

            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = wait_setting(&self.settings, |s| Duration::from_secs(s.tax_poll_secs)) => {}
            }
        }
    }

    async fn run_upload(&self, cancel: CancellationToken) {
        loop {
            if cancel.is_cancelled() {
                break;
            }

            match self.upload_once(cancel.clone()).await {
                Ok(true) => {
                    // Còn dữ liệu chưa upload thành công.
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = self.upload_notify.notified() => {},
                        _ = wait_setting(&self.settings, |s| Duration::from_secs(s.upload_retry_secs)) => {},
                    }
                }
                Ok(false) => {
                    // Không còn dữ liệu cần upload.
                    // Chờ thông báo để tránh truy vấn SQLite liên tục.
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = self.upload_notify.notified() => {},
                    }
                }
                Err(error) => {
                    eprintln!("[tax-sync] Upload iteration failed: {error:#}");

                    // Lỗi tổng thể: thử lại sau upload_retry_secs,
                    // hoặc chạy ngay khi có thông báo mới.
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = self.upload_notify.notified() => {},
                        _ = wait_setting(&self.settings, |s| Duration::from_secs(s.upload_retry_secs)) => {},
                    }
                }
            }
        }
    }

    async fn run_update(&self, lane: Lane, cancel: CancellationToken) {
        loop {
            if cancel.is_cancelled() {
                break;
            }

            // Kiểm tra database ngay khi khởi động,
            // sau đó chờ thông báo hoặc đến lịch retry.
            let retry = match self.update_once(lane, cancel.clone()).await {
                Ok(has_pending) => has_pending,
                Err(error) => {
                    eprintln!("[tax-sync] Update iteration failed: {error:#}");
                    true
                }
            };

            match lane {
                Lane::Normal => tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = self.update_notify.notified() => {},
                    // Không còn công việc thì chỉ chờ thông báo.
                    _ = wait_setting(&self.settings, |s| Duration::from_secs(s.tax_retry_secs)), if retry => {},
                },
                // Không dùng thông báo vì notify_one chỉ đánh thức một luồng;
                // khi không có MST nào bị giảm tốc, mỗi lượt gần như miễn phí.
                Lane::Slowed => tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = wait_setting(&self.settings, |s| Duration::from_secs(s.tax_retry_secs)) => {},
                },
            }
        }
    }

    async fn upload_once(&self, cancel: CancellationToken) -> Result<bool> {
        if cancel.is_cancelled() {
            return Ok(false);
        }

        // Lấy cả tài khoản đang bị khóa đăng nhập ứng dụng: lưu qua web không
        // cần tài khoản ứng dụng khai báo ở đây.
        let accounts = self.db.get_enabled_tax_accounts(false, false)?;
        let mut has_pending = false;

        for account in accounts.iter().filter(|account| account.auto_sync) {
            if cancel.is_cancelled() {
                return Ok(false);
            }

            // Lỗi của một tài khoản không được dừng các tài khoản còn lại.
            match self.upload_account(&account.tax_code, &cancel).await {
                Ok(pending) => has_pending |= pending,
                Err(err) => eprintln!(
                    "[tax-sync] Upload account failed for {}: {err:#}",
                    account.tax_code
                ),
            }
        }

        Ok(has_pending && !cancel.is_cancelled())
    }

    /// Đẩy một lượt hóa đơn của một MST. Trả true khi còn hóa đơn phải đẩy tiếp.
    async fn upload_account(&self, tax_code: &str, cancel: &CancellationToken) -> Result<bool> {
        let web = self.web_uploader.as_deref();
        let _lease = match web {
            Some(web) if !web.try_begin(tax_code) => return Ok(true),
            Some(web) => Some(UploadLease { web, tax_code }),
            None => None,
        };

        // Đọc lại sau khi giữ quyền: người dùng có thể vừa tắt tự động đồng bộ
        // trong lúc các MST trước đang được đẩy.
        let account = self.db.get_tax_account(tax_code)?;
        if !account.enabled || !account.auto_sync {
            return Ok(false);
        }

        let web = web.filter(|web| web.is_ready(&account));
        if web.is_none() && account.app_auth_blocked {
            return Ok(false);
        }

        let invoice_db = InvoiceDatabase::open_existing(&self.invoice_db_dir, tax_code)?;
        let fetch_size = self.settings.borrow().upload_fetch_size();
        let invoices = invoice_db.get_invoices_pending_upload(tax_code, fetch_size)?;
        if invoices.is_empty() {
            return Ok(false);
        }

        let target = match web {
            Some(web) => Some(UploadTarget::Web {
                web,
                account: &account,
            }),
            None => {
                let type_app = TypeApp::try_from(account.type_app.as_str())?;
                match self.ensure_valid_app_token(&account).await {
                    Ok(token) => token.map(|token| UploadTarget::App { token, type_app }),
                    Err(error) => {
                        eprintln!(
                            "[tax-sync] App authentication failed: tax_code={tax_code}, error={error:#}"
                        );
                        None
                    }
                }
            }
        };

        if cancel.is_cancelled() {
            return Ok(false);
        }

        if let Some(target) = target {
            self.invoices_pending_upload(
                &invoice_db,
                tax_code,
                1,
                &invoices,
                target,
                cancel.clone(),
            )
            .await?;
        }

        Ok(invoice_db.has_pending_uploads(tax_code)?)
    }

    async fn run_once(&self, lane: Lane, cancel: CancellationToken) -> Result<()> {
        if lane == Lane::Slowed && self.request_queue.slowed_tax_codes().is_empty() {
            return Ok(());
        }

        if lane == Lane::Normal {
            let accounts_error = self.db.get_enabled_tax_accounts(true, false)?;
            self.observer.on_notification(&accounts_error);
        }

        let accounts = self.db.get_enabled_tax_accounts(false, false)?;

        for account in accounts {
            if cancel.is_cancelled() {
                break;
            }

            let Some(_claim) = self.claim(lane, Job::List, &account.tax_code).await else {
                continue;
            };

            // Cập nhật trạng thái/thời gian đồng bộ trong database chính.
            if let Err(err) = self.db.update_sync_time(&account.tax_code) {
                eprintln!(
                    "[tax-sync] Update sync time failed for {}: {err}",
                    account.tax_code
                );
            }

            // Tạo database hóa đơn riêng cho từng mã số thuế.
            let invoice_db =
                match InvoiceDatabase::open_existing(&self.invoice_db_dir, &account.tax_code) {
                    Ok(db) => db,
                    Err(err) => {
                        eprintln!(
                            "[tax-sync] Open invoice database failed for {}: {err}",
                            account.tax_code
                        );
                        continue;
                    }
                };

            // Khởi tạo bảng và index nếu chưa tồn tại.
            if let Err(err) = invoice_db.initialize() {
                eprintln!(
                    "[tax-sync] Initialize invoice database failed for {}: {err}",
                    account.tax_code
                );
                continue;
            }

            if cancel.is_cancelled() {
                break;
            }

            // Mọi thao tác hóa đơn của tài khoản này dùng invoice_db.
            if let Err(error) = self
                .process_account(&account, &invoice_db, cancel.clone())
                .await
            {
                eprintln!("[tax-sync] Account {} failed: {error:#}", account.tax_code);

                if is_rate_limited(&error) {
                    eprintln!(
                        "[tax-sync] Account {} bị HTTP 429, bỏ qua và chuyển sang tài khoản tiếp theo",
                        account.tax_code
                    );
                    continue;
                }
            }
        }

        Ok(())
    }

    async fn update_once(&self, lane: Lane, cancel: CancellationToken) -> Result<bool> {
        if cancel.is_cancelled() {
            return Ok(false);
        }

        if lane == Lane::Slowed && self.request_queue.slowed_tax_codes().is_empty() {
            return Ok(false);
        }

        let accounts = self.db.get_enabled_tax_accounts(false, false)?;
        let mut has_pending = false;

        for account in accounts {
            if cancel.is_cancelled() {
                return Ok(false);
            }

            // Luồng thường vẫn phải theo dõi hóa đơn chờ của MST bị giảm tốc,
            // để nhận lại ngay khi MST đó hết bị giảm tốc.
            if lane == Lane::Slowed && !self.in_lane(lane, &account.tax_code) {
                continue;
            }

            // Lỗi của một tài khoản không được dừng các tài khoản còn lại.
            let invoice_db =
                match InvoiceDatabase::open_existing(&self.invoice_db_dir, &account.tax_code) {
                    Ok(db) => db,
                    Err(err) => {
                        eprintln!(
                            "[tax-sync] Open invoice database failed for {}: {err}",
                            account.tax_code
                        );
                        continue;
                    }
                };

            // Không còn hóa đơn thiếu chi tiết thì không cần đăng nhập.
            match invoice_db.has_pending_updates(&account.tax_code) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(err) => {
                    eprintln!(
                        "[tax-sync] Check pending updates failed for {}: {err:#}",
                        account.tax_code
                    );
                    continue;
                }
            }

            let Some(_claim) = self.claim(lane, Job::Detail, &account.tax_code).await else {
                has_pending = true;
                continue;
            };

            // Mọi thao tác hóa đơn của tài khoản này dùng invoice_db.
            if let Err(error) = self
                .process_account_update(&account, &invoice_db, cancel.clone())
                .await
            {
                eprintln!("[tax-sync] Account {} failed: {error:#}", account.tax_code);

                if is_rate_limited(&error) {
                    eprintln!(
                        "[tax-sync] Account {} bị HTTP 429, bỏ qua và chuyển sang tài khoản tiếp theo",
                        account.tax_code
                    );
                    has_pending = true;
                    continue;
                }
            }

            if cancel.is_cancelled() {
                return Ok(false);
            }

            match invoice_db.has_pending_updates(&account.tax_code) {
                Ok(true) => has_pending = true,
                Ok(false) => {}
                Err(err) => {
                    eprintln!(
                        "[tax-sync] Check pending updates failed for {}: {err:#}",
                        account.tax_code
                    );
                }
            }
        }

        Ok(has_pending)
    }

    async fn process_account_update(
        &self,
        account: &TaxAccount,
        invoice_db: &InvoiceDatabase,
        cancel: CancellationToken,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Ok(());
        }

        let invoice_types = parse_invoice_types(&account.invoice_type)?;

        if invoice_types.is_empty() {
            return Ok(());
        }

        // Không bắt đầu đăng nhập nếu worker đã được yêu cầu dừng.
        if cancel.is_cancelled() {
            return Ok(());
        }

        let token = self.ensure_valid_token(account, &cancel).await?;

        let result = self
            .retry_details(account, invoice_db, &invoice_types, &token, &cancel)
            .await;

        match self.renew_tax_token(result, account, &token, &cancel).await? {
            Some(token) => {
                self.retry_details(account, invoice_db, &invoice_types, &token, &cancel)
                    .await
            }
            None => Ok(()),
        }
    }

    async fn retry_details(
        &self,
        account: &TaxAccount,
        invoice_db: &InvoiceDatabase,
        invoice_types: &[u8],
        token: &str,
        cancel: &CancellationToken,
    ) -> Result<()> {
        // Nếu đăng nhập xong mới nhận yêu cầu dừng, không xử lý tiếp.
        if cancel.is_cancelled() {
            return Ok(());
        }

        let service = TaxSyncService::new(
            account.tax_code.clone(),
            self.upload_notify.clone(),
            self.update_notify.clone(),
            self.captcha_solver.clone(),
            self.request_queue.clone(),
            cancel.clone(),
        )?;

        for invoice_type in invoice_types {
            if cancel.is_cancelled() {
                break;
            }

            let (completed, failed) = service
                .retry_pending_details(
                    &invoice_db,
                    &account.tax_code,
                    *invoice_type,
                    token,
                    DETAIL_BATCH_SIZE, // Số hóa đơn mỗi batch,
                    self.observer.as_ref(),
                )
                .await?;

            println!(
                "[tax-sync] Detail retry: tax_code={}, type={}, completed={}, failed={}",
                account.tax_code, invoice_type, completed, failed
            );

            if cancel.is_cancelled() {
                break;
            }
        }

        Ok(())
    }

    async fn process_account(
        &self,
        account: &TaxAccount,
        invoice_db: &InvoiceDatabase,
        cancel: CancellationToken,
    ) -> Result<()> {
        // Không bắt đầu xử lý tài khoản mới nếu đã có yêu cầu dừng.
        if cancel.is_cancelled() {
            return Ok(());
        }

        let invoice_types = parse_invoice_types(&account.invoice_type)?;

        if invoice_types.is_empty() {
            return Ok(());
        }

        // Đăng nhập đi qua hàng đợi chung nên có thể phải chờ;
        // yêu cầu dừng sẽ hủy ngay lượt đăng nhập đang dở.
        let token = self.ensure_valid_token(account, &cancel).await?;

        if cancel.is_cancelled() {
            return Ok(());
        }

        self.seed_days(account, &invoice_db, &invoice_types).await?;

        let result = self
            .sync_days(account, invoice_db, &invoice_types, &token, &cancel)
            .await;

        match self.renew_tax_token(result, account, &token, &cancel).await? {
            Some(token) => {
                self.sync_days(account, invoice_db, &invoice_types, &token, &cancel)
                    .await
            }
            None => Ok(()),
        }
    }

    async fn sync_days(
        &self,
        account: &TaxAccount,
        invoice_db: &InvoiceDatabase,
        invoice_types: &[u8],
        token: &str,
        cancel: &CancellationToken,
    ) -> Result<()> {
        for invoice_type in invoice_types {
            if cancel.is_cancelled() {
                break;
            }

            let dates = invoice_db.get_incomplete_days(&account.tax_code, *invoice_type, 2)?;

            for date in dates {
                eprintln!(
                    "[tax-sync] tax_code={}, type={}, date={}",
                    account.tax_code, invoice_type, date
                );
                if cancel.is_cancelled() {
                    break;
                }

                if let Err(error) = self
                    .sync_one_day(
                        account,
                        invoice_db,
                        *invoice_type,
                        &date,
                        token,
                        cancel.clone(),
                    )
                    .await
                {
                    eprintln!(
                        "[tax-sync] tax_code={}, type={}, date={}: {error:#}",
                        account.tax_code, invoice_type, date
                    );

                    // Nếu gặp 429 hoặc token bị từ chối thì dừng toàn bộ account
                    // hiện tại, không quét tiếp các ngày và loại hóa đơn khác.
                    if is_rate_limited(&error) || is_token_rejected(&error) {
                        return Err(error);
                    }
                }

                // Nếu vừa hoàn thành một ngày mà nhận tín hiệu dừng,
                // không tiếp tục sang ngày tiếp theo.
                if cancel.is_cancelled() {
                    break;
                }
            }
        }

        Ok(())
    }

    /// Tạo các bản ghi ngày từ start_date đến hôm nay.
    ///
    /// ON CONFLICT DO NOTHING trong ensure_sync_days giúp giữ nguyên
    /// trạng thái của các ngày đã được xử lý trước đó.
    async fn seed_days(
        &self,
        account: &TaxAccount,
        invoice_db: &InvoiceDatabase,
        invoice_types: &[u8],
    ) -> Result<()> {
        let start = NaiveDate::parse_from_str(&account.start_date, "%Y-%m-%d")?;

        let today = vietnam_today().await?;

        if start > today {
            // Chưa đến ngày cần đồng bộ, không tạo ngày.
            return Ok(());
        }

        let mut date = start;
        let mut dates = Vec::new();

        loop {
            dates.push(date.format("%Y-%m-%d").to_string());

            if date >= today {
                break;
            }

            date = date
                .succ_opt()
                .ok_or_else(|| anyhow!("Không thể tăng ngày đồng bộ"))?;
        }

        // Ghi toàn bộ ngày trong một transaction thay vì mở kết nối cho từng ngày.
        invoice_db.ensure_sync_days(&account.tax_code, invoice_types, &dates)?;

        Ok(())
    }

    /// Đăng nhập cơ quan thuế qua hàng đợi chung, tự giải captcha.
    async fn login_tax(
        &self,
        account: &TaxAccount,
        password: &str,
        cancel: &CancellationToken,
    ) -> std::result::Result<LoginResponse, TaxSyncError> {
        self.auth
            .login(
                account,
                password,
                &self.request_queue,
                cancel,
                |captcha_content| {
                    let solver = Arc::clone(&self.captcha_solver);
                    let svg = captcha_content.to_string();

                    async move { solver.solve(&svg).map_err(TaxSyncError::Authentication) }
                },
            )
            .await
    }

    /// Kiểm tra đăng nhập theo yêu cầu của người dùng trên giao diện.
    /// MST đang bị tạm dừng thì báo lỗi ngay thay vì để người dùng chờ.
    pub async fn check_tax_login(
        &self,
        account: &TaxAccount,
        password: &str,
    ) -> std::result::Result<LoginResponse, TaxSyncError> {
        self.login_tax(account, password, &CancellationToken::new())
            .await
    }

    async fn ensure_valid_token(
        &self,
        account: &TaxAccount,
        cancel: &CancellationToken,
    ) -> Result<String> {
        if let (Some(token), Some(expires_at)) = (
            account.token.as_deref(),
            account.token_expires_at.as_deref(),
        ) {
            if !token.trim().is_empty() && token_is_valid(expires_at) {
                return Ok(token.to_string());
            }
        }
        let store = SecretStore::new();
        let password = store.get_secret(&account.password_key).map_err(|error| {
            anyhow!(
                "Không đọc được mật khẩu Keychain cho tài khoản {}: {error:#}",
                account.tax_code
            )
        })?;

        let login = self
            .login_tax(account, &password, cancel)
            .await
            .map_err(|error| {
                // Bị chặn tạm thời hoặc bị dừng không phải là sai tài khoản:
                // không tính vào số lần lỗi dẫn đến khóa tài khoản.
                if matches!(
                    error,
                    TaxSyncError::RateLimited { .. } | TaxSyncError::Cancelled
                ) {
                    return error.into();
                }

                let message = format!(
                    "Đăng nhập cơ quan thuế thất bại cho {}: {error}",
                    account.tax_code
                );

                if let Err(db_error) = self.db.set_auth_failure(&account.tax_code, &message) {
                    eprintln!(
                        "Không thể cập nhật trạng thái đăng nhập thất bại cho {}: {}",
                        account.tax_code, db_error
                    );
                }

                anyhow!("{}", message)
            })?;

        let lifetime = login
            .expires_in
            .unwrap_or((TOKEN_LIFETIME_HOURS * 60 * 60) as u64);

        let expires_at = (Utc::now() + ChronoDuration::seconds(lifetime as i64)).to_rfc3339();

        // Cần bổ sung phương thức này trong database.rs.
        self.db
            .set_auth_success(&account.tax_code, &login.token, &expires_at)?;

        Ok(login.token)
    }

    /// Lượt chạy bị cơ quan thuế từ chối token thì trả token mới để chạy lại;
    /// kết quả khác giữ nguyên.
    async fn renew_tax_token(
        &self,
        result: Result<()>,
        account: &TaxAccount,
        rejected: &str,
        cancel: &CancellationToken,
    ) -> Result<Option<String>> {
        let error = match result {
            Ok(()) => return Ok(None),
            Err(error) if is_token_rejected(&error) => error,
            Err(error) => return Err(error),
        };

        match self.account_after_rejection(TokenKind::Tax, &account.tax_code, rejected)? {
            Some(account) => Ok(Some(self.ensure_valid_token(&account, cancel).await?)),
            None => Err(error),
        }
    }

    /// Bỏ token vừa bị từ chối và trả tài khoản để lấy token mới.
    ///
    /// Trả None khi không nên thử lại: tài khoản đã tắt hoặc bị khóa đăng
    /// nhập, hoặc vừa mới xin lại token.
    fn account_after_rejection(
        &self,
        kind: TokenKind,
        tax_code: &str,
        rejected: &str,
    ) -> Result<Option<TaxAccount>> {
        let account = self.db.get_tax_account(tax_code)?;
        let (current, blocked) = match kind {
            TokenKind::Tax => (&account.token, account.auth_blocked),
            TokenKind::App => (&account.app_token, account.app_auth_blocked),
        };

        if !account.enabled || blocked {
            return Ok(None);
        }

        // Luồng khác đã lưu token mới: dùng luôn, không đăng nhập thêm.
        if current
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty() && token != rejected)
        {
            return Ok(Some(account));
        }

        {
            let mut renewals = self.renewals.lock().unwrap_or_else(|e| e.into_inner());
            let key = (kind, tax_code.to_string());
            if renewals
                .get(&key)
                .is_some_and(|last| last.elapsed() < TOKEN_RENEW_INTERVAL)
            {
                return Ok(None);
            }
            renewals.insert(key, Instant::now());
        }

        eprintln!("[tax-sync] Token {kind:?} của {tax_code} bị từ chối, lấy token mới");
        match kind {
            TokenKind::Tax => self.db.clear_rejected_token(tax_code, rejected)?,
            TokenKind::App => self.db.clear_rejected_app_token(tax_code, rejected)?,
        }

        Ok(Some(self.db.get_tax_account(tax_code)?))
    }

    async fn ensure_valid_app_token(
        &self,
        account: &TaxAccount,
    ) -> Result<Option<ApplicationLoginResponse>> {
        // Chỉ xử lý token ứng dụng khi bật đồng bộ lên ERP.
        if !account.auto_sync {
            return Ok(None);
        }

        // Bản cũ lưu mã đơn vị của vaOne vào org_unit_id thay vì UUID. Làm mới
        // token không trả đơn vị nên phải đăng nhập lại để lấy đúng UUID.
        let needs_login = account.type_app == "vaOne"
            && !account
                .org_unit_id
                .as_deref()
                .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());

        // Token ứng dụng còn hạn thì sử dụng lại.
        if let (false, Some(token), Some(expires_at)) = (
            needs_login,
            account.app_token.as_deref(),
            account.app_token_expires_at.as_deref(),
        ) {
            if !token.trim().is_empty() && token_is_valid(expires_at) {
                return Ok(Some(ApplicationLoginResponse {
                    org_unit: account.org_unit.clone(),
                    year: Some(get_current_year()),
                    lang: Some("vi".to_string()),
                    org_unit_id: account.org_unit_id.clone(),
                    tenant_id: account.tenant_id.clone(),
                    access_token: token.to_string(),
                    expires_in: None,
                    refresh_token: account.app_refresh_token.clone(),
                    token_type: account
                        .app_token_type
                        .clone()
                        .unwrap_or_else(|| "Bearer".to_string()),
                    url_api: account.url_api.clone(),
                    org_units: vec![],
                }));
            }
        }
        let store = SecretStore::new();

        let password_key = account
            .pass_app_key
            .as_deref()
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| {
                anyhow!(
                    "Chưa cấu hình Keychain password cho ứng dụng của tài khoản {}",
                    account.tax_code
                )
            })?;

        let password = store.get_secret(password_key).map_err(|error| {
            anyhow!(
                "Không đọc được mật khẩu ứng dụng từ Keychain cho tài khoản {}: {error:#}",
                account.tax_code
            )
        })?;

        // Thử refresh token trước nếu là vaOne.
        let login: ApplicationLoginResponse =
            if matches!(account.type_app.as_str(), "vaOne" | "vaShop") {
                if let Some(refresh_token) = account
                    .app_refresh_token
                    .as_deref()
                    .filter(|token| !needs_login && !token.trim().is_empty())
                {
                    let type_app = TypeApp::try_from(account.type_app.as_str())?;
                    match self
                        .auth
                        .refresh_vaone_token(
                            refresh_token,
                            &account.tenant_id,
                            &type_app,
                            &account.url_api,
                        )
                        .await
                    {
                        // Làm mới token không trả tenant và đơn vị: giữ giá trị đã lưu.
                        Ok(token) => ApplicationLoginResponse {
                            tenant_id: account.tenant_id.clone(),
                            org_unit_id: account.org_unit_id.clone(),
                            ..token
                        },
                        Err(error) => {
                            eprintln!(
                                "[tax-sync] Refresh app token failed, will login again: \
                         tax_code={}, error={:#}",
                                account.tax_code, error
                            );

                            self.login_application(account, &password).await?
                        }
                    }
                } else {
                    self.login_application(account, &password).await?
                }
            } else {
                self.login_application(account, &password).await?
            };

        // vaOnline không trả expires_in nên cần thời hạn mặc định phù hợp
        // với chính sách token thực tế của API vaOnline.
        let lifetime = login
            .expires_in
            .unwrap_or((TOKEN_LIFETIME_HOURS * 3600) as u64);

        let expires_at = (Utc::now() + ChronoDuration::seconds(lifetime as i64)).to_rfc3339();

        self.db.set_app_auth_success(
            &account.tax_code,
            &login.access_token,
            login.refresh_token.as_deref(),
            &login.token_type,
            &expires_at,
            login.org_unit_id.as_deref(),
            login.tenant_id.as_deref(),
        )?;

        Ok(Some(login))
    }

    async fn login_application(
        &self,
        account: &TaxAccount,
        password: &str,
    ) -> Result<ApplicationLoginResponse> {
        let type_app = TypeApp::try_from(account.type_app.as_str())?;
        self.auth
            .check_application_login(account, password, &type_app)
            .await
            .map_err(|error| {
                let message = format!(
                    "Đăng nhập ứng dụng {} thất bại cho {}: {error}",
                    account.type_app, account.tax_code
                );

                if let Err(db_error) = self.db.set_app_auth_failure(&account.tax_code, &message) {
                    eprintln!(
                        "Không thể cập nhật trạng thái đăng nhập ứng dụng cho {}: {}",
                        account.tax_code, db_error
                    );
                }

                anyhow::anyhow!("{}", message)
            })
    }

    async fn sync_one_day(
        &self,
        account: &TaxAccount,
        invoice_db: &InvoiceDatabase,
        invoice_type: u8,
        date: &str,
        token: &str,
        cancel: CancellationToken,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Ok(());
        }

        let service = TaxSyncService::new(
            account.tax_code.clone(),
            self.upload_notify.clone(),
            self.update_notify.clone(),
            self.captcha_solver.clone(),
            self.request_queue.clone(),
            cancel.clone(),
        )?;

        let request = SyncRequest {
            tax_code: account.tax_code.clone(),
            invoice_type,
            from_date: date.to_string(),
            to_date: date.to_string(),
            token: token.to_string(),
            delay_ms: self.settings.borrow().tax_delay_ms,
        };
        if cancel.is_cancelled() {
            return Ok(());
        }
        invoice_db.set_day_running(&account.tax_code, invoice_type, date)?;

        let result = service
            .run(&invoice_db, request, self.observer.as_ref())
            .await;

        if let Err(error) = result {
            if is_rate_limited(&error) || is_token_rejected(&error) {
                // Giữ ngày ở trạng thái pending để lần sau tiếp tục.
                invoice_db.set_day_pending(&account.tax_code, invoice_type, date)?;

                // Trả nguyên lỗi, không chuyển thành String.
                return Err(error);
            }

            return Err(error);
        }

        if cancel.is_cancelled() {
            // Không đánh dấu completed nếu quá trình bị dừng.
            // Ngày cần được giữ ở trạng thái có thể retry.
            invoice_db.set_day_pending(&account.tax_code, invoice_type, date)?;
            return Ok(());
        }

        Ok(())
    }

    async fn send_batch(&self, target: &UploadTarget<'_>, payload: &Value) -> Result<Value> {
        match target {
            UploadTarget::App { token, type_app } => {
                Ok(self.auth.post_data(payload, token, type_app).await?)
            }
            UploadTarget::Web { web, account } => {
                web.save(account, payload).await.map(|()| Value::Null)
            }
        }
    }

    async fn renew_upload_target(
        &self,
        target: &UploadTarget<'_>,
        tax_code: &str,
    ) -> Result<Option<UploadTarget<'static>>> {
        let UploadTarget::App { token, .. } = target else {
            return Ok(None);
        };
        let Some(account) =
            self.account_after_rejection(TokenKind::App, tax_code, &token.access_token)?
        else {
            return Ok(None);
        };
        let type_app = TypeApp::try_from(account.type_app.as_str())?;

        Ok(self
            .ensure_valid_app_token(&account)
            .await?
            .map(|token| UploadTarget::App { token, type_app }))
    }

    async fn invoices_pending_upload(
        &self,
        invoice_db: &InvoiceDatabase,
        tax_code: &str,
        invoice_type: u8,
        invoices: &Vec<InvoiceUpload>,
        mut target: UploadTarget<'_>,
        cancel: CancellationToken,
    ) -> Result<Value> {
        let batch_size = self.settings.borrow().upload_batch_size.max(1) as usize;

        let total = invoices.len();

        if cancel.is_cancelled() {
            return Ok(Value::Array(Vec::new()));
        }

        if total == 0 {
            report_upload_progress(
                self.observer.as_ref(),
                tax_code,
                invoice_type,
                &[],
                TaskStatus::Completed,
                0,
                0,
                "Không có hóa đơn cần upload",
                Some(true),
                None,
            );

            return Ok(Value::Array(Vec::new()));
        }

        let mut results = Vec::new();

        let mut processed = 0usize;
        let mut uploaded = 0usize;
        let mut failed = 0usize;

        let total_batches = total.div_ceil(batch_size);

        // Thông báo bắt đầu upload.
        report_upload_progress(
            self.observer.as_ref(),
            tax_code,
            invoice_type,
            invoices,
            TaskStatus::Running,
            0,
            total,
            format!("Có {total} hóa đơn cần upload"),
            None,
            None,
        );

        for (batch_index, batch) in invoices.chunks(batch_size).enumerate() {
            // Không bắt đầu batch mới khi đã nhận yêu cầu dừng.
            if cancel.is_cancelled() {
                break;
            }

            let batch_number = batch_index + 1;

            report_upload_progress(
                self.observer.as_ref(),
                tax_code,
                invoice_type,
                batch,
                TaskStatus::Running,
                processed,
                total,
                format!(
                    "Đang upload batch {}/{} ({} hóa đơn)",
                    batch_number,
                    total_batches,
                    batch.len()
                ),
                None,
                None,
            );

            let payload = upload_payload(batch);

            // Chờ kết quả request để xác định trạng thái DB.
            let mut sent = self.send_batch(&target, &payload).await;

            // Ứng dụng từ chối token: lấy token mới rồi gửi lại lô này một lần.
            let mut stop = false;
            if sent.as_ref().is_err_and(is_token_rejected) {
                match self.renew_upload_target(&target, tax_code).await {
                    Ok(Some(renewed)) => {
                        target = renewed;
                        sent = self.send_batch(&target, &payload).await;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        sent = Err(error);
                        stop = true;
                    }
                }
                // Vẫn bị từ chối thì các lô sau cũng vậy.
                stop |= sent.as_ref().is_err_and(is_token_rejected);
            }
            stop |= sent.is_err() && matches!(target, UploadTarget::Web { .. });
            match sent {
                Ok(result) => {
                    let mut batch_success = 0usize;
                    let mut batch_failed = 0usize;

                    for invoice in batch {
                        match invoice_db.set_upload_completed(
                            tax_code,
                            invoice.invoice_type,
                            &invoice.invoice_key,
                        ) {
                            Ok(()) => batch_success += 1,

                            Err(err) => {
                                batch_failed += 1;

                                eprintln!(
                                    "[tax-sync] Mark upload completed failed: key={}, error={}",
                                    invoice.invoice_key, err
                                );
                            }
                        }
                    }

                    uploaded += batch_success;
                    failed += batch_failed;

                    processed += batch.len();

                    println!(
                        "[tax-sync] Upload thành công: count={}, db_success={}, db_failed={}",
                        batch.len(),
                        batch_success,
                        batch_failed
                    );

                    results.push(result);

                    report_upload_progress(
                        self.observer.as_ref(),
                        tax_code,
                        invoice_type,
                        batch,
                        TaskStatus::Running,
                        processed,
                        total,
                        format!(
                            "Đã upload batch {}/{}: {} hóa đơn thành công",
                            batch_number, total_batches, batch_success
                        ),
                        Some(batch_failed == 0),
                        if batch_failed > 0 {
                            Some(format!(
                                "{} hóa đơn không cập nhật được trạng thái SQLite",
                                batch_failed
                            ))
                        } else {
                            None
                        },
                    );
                }

                Err(err) => {
                    let message = err.to_string();

                    let mut batch_failed = 0usize;

                    for invoice in batch {
                        if let Err(db_err) = invoice_db.set_upload_failed(
                            tax_code,
                            invoice.invoice_type,
                            &invoice.invoice_key,
                            &message,
                        ) {
                            eprintln!(
                                "[tax-sync] Mark upload failed failed: key={}, error={}",
                                invoice.invoice_key, db_err
                            );
                        }

                        batch_failed += 1;
                    }

                    failed += batch_failed;
                    processed += batch.len();

                    eprintln!(
                        "[tax-sync] Upload thất bại: count={}, error={}",
                        batch.len(),
                        message
                    );

                    report_upload_progress(
                        self.observer.as_ref(),
                        tax_code,
                        invoice_type,
                        batch,
                        TaskStatus::Running,
                        processed,
                        total,
                        format!("Upload batch {}/{} thất bại", batch_number, total_batches),
                        Some(false),
                        Some(message),
                    );
                }
            }

            // Hoàn tất cập nhật trạng thái batch hiện tại rồi mới dừng.
            // Web vừa đóng, lưu lỗi hoặc không lấy được token mới: dừng lượt này
            // để lượt sau chọn lại đường gửi.
            if cancel.is_cancelled() || stop {
                break;
            }

            // Delay giữa các batch.
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = wait_setting(&self.settings, |s| Duration::from_millis(s.upload_delay_ms)) => {}
            }
        }

        // Kết thúc upload.
        if cancel.is_cancelled() {
            report_upload_progress(
                self.observer.as_ref(),
                tax_code,
                invoice_type,
                &[],
                TaskStatus::Cancelled,
                processed,
                total,
                format!(
                    "Đã hủy upload: thành công {}, thất bại {}",
                    uploaded, failed
                ),
                None,
                None,
            );
        } else if failed > 0 {
            report_upload_progress(
                self.observer.as_ref(),
                tax_code,
                invoice_type,
                &[],
                TaskStatus::CompletedWithErrors,
                processed,
                total,
                format!(
                    "Upload hoàn tất: thành công {}, thất bại {}",
                    uploaded, failed
                ),
                Some(false),
                None,
            );
        } else {
            report_upload_progress(
                self.observer.as_ref(),
                tax_code,
                invoice_type,
                &[],
                TaskStatus::Completed,
                processed,
                total,
                format!("Upload thành công {} hóa đơn", uploaded),
                Some(true),
                None,
            );
        }

        Ok(Value::Array(results))
    }
}

fn token_is_valid(expires_at: &str) -> bool {
    let Ok(expiry) = DateTime::parse_from_rfc3339(expires_at) else {
        return false;
    };

    // Đăng nhập lại sớm hơn 5 phút để tránh token hết hạn giữa lúc đồng bộ.
    let safety_margin = ChronoDuration::minutes(5);

    Utc::now() + safety_margin < expiry.with_timezone(&Utc)
}

fn report_upload_progress(
    observer: &dyn SyncObserver,
    tax_code: &str,
    invoice_type: u8,
    batch: &[InvoiceUpload],
    status: TaskStatus,
    completed: usize,
    total: usize,
    message: impl Into<String>,
    success: Option<bool>,
    error: Option<String>,
) {
    // Một lô có thể gồm nhiều loại hóa đơn và nhiều ngày.
    let mut invoice_types: Vec<u8> = batch.iter().map(|item| item.invoice_type).collect();
    invoice_types.sort_unstable();
    invoice_types.dedup();
    let dates = || {
        batch
            .iter()
            .filter_map(|item| invoice_date_vietnam(&item.invoice).ok())
    };
    let invoice_date = dates().min();
    let invoice_date_to = dates().max().filter(|to| Some(to) != invoice_date.as_ref());

    observer.on_progress(TaskProgress {
        tax_code: tax_code.to_string(),
        task: InvoiceTask::Upload,
        status,
        completed,
        total: Some(total),
        message: message.into(),
        invoice_type,
        invoice_types,
        invoice_date,
        invoice_date_to,
        invoice_number: None,
        invoice_serial: None,
        success,
        error,
        current_invoice: None,
    });
}

pub(crate) fn is_rate_limited(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<TaxSyncError>()
        .is_some_and(TaxSyncError::is_rate_limited)
}

pub(crate) fn is_token_rejected(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<TaxSyncError>()
        .is_some_and(TaxSyncError::is_token_rejected)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stub;

    impl CaptchaSolver for Stub {
        fn solve(&self, _svg: &str) -> std::result::Result<String, String> {
            Err("không dùng trong test".to_string())
        }
    }

    impl SyncObserver for Stub {
        fn on_progress(&self, _progress: TaskProgress) {}
        fn on_notification(&self, _tax_accounts: &Vec<TaxAccount>) {}
    }

    #[tokio::test(start_paused = true)]
    async fn blocked_tax_code_moves_to_slowed_lane() {
        let dir = std::env::temp_dir().join(format!("vaone-worker-{}", uuid::Uuid::new_v4()));
        let worker = TaxSyncWorker::new(
            Database::new(dir.join("test.sqlite3")).unwrap(),
            dir.join("invoices"),
            Arc::new(Stub),
            Arc::new(Stub),
            TaxSyncWorkerConfig::new(SyncSettings::default()),
        )
        .unwrap();
        let claim = |lane, tax_code| worker.claim(lane, Job::Detail, tax_code);

        let held = claim(Lane::Normal, "A").await;
        assert!(held.is_some());
        assert!(claim(Lane::Slowed, "A").await.is_none());

        worker
            .request_queue
            .set_tax_code_cooldown("A", Duration::from_secs(180))
            .await;
        assert!(claim(Lane::Slowed, "A").await.is_none(), "đang tạm dừng");
        assert!(claim(Lane::Normal, "B").await.is_some());

        tokio::time::sleep(Duration::from_secs(181)).await;
        assert!(claim(Lane::Slowed, "A").await.is_none(), "luồng kia còn giữ");
        drop(held);
        assert!(claim(Lane::Normal, "A").await.is_none());
        assert!(claim(Lane::Slowed, "A").await.is_some());

        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Web giả: ghi lại các lô nhận được, lưu lỗi khi `fail` bật.
    #[derive(Default)]
    struct FakeWeb {
        fail: AtomicBool,
        manual: AtomicBool,
        saved: Mutex<Vec<Value>>,
    }

    #[async_trait]
    impl WebUploader for FakeWeb {
        fn try_begin(&self, _tax_code: &str) -> bool {
            !self.manual.load(Ordering::SeqCst)
        }
        fn finish(&self, _tax_code: &str) {}
        fn is_ready(&self, _account: &TaxAccount) -> bool {
            true
        }
        async fn save(&self, _account: &TaxAccount, payload: &Value) -> Result<()> {
            if self.fail.load(Ordering::SeqCst) {
                return Err(anyhow!("web lưu lỗi"));
            }
            self.saved.lock().unwrap().push(payload.clone());
            Ok(())
        }
    }

    #[tokio::test(start_paused = true)]
    async fn auto_sync_saves_through_web_and_marks_status() {
        const TAX: &str = "0101234567";
        let dir = std::env::temp_dir().join(format!("vaone-web-{}", uuid::Uuid::new_v4()));
        let db = Database::new(dir.join("test.sqlite3")).unwrap();
        db.connect()
            .unwrap()
            .execute(
                "INSERT INTO tax_accounts (tax_code, username, password_key, start_date, auto_sync, type_app)
                 VALUES (?1, 'u', 'k', '2026-12-01', 1, 'vaShop')",
                [TAX],
            )
            .unwrap();

        let invoices = InvoiceDatabase::for_tax_code(dir.join("invoices"), TAX).unwrap();
        invoices.ensure_sync_day(TAX, 1, "2026-12-20").unwrap();
        for key in ["a", "b"] {
            invoices
                .connect()
                .unwrap()
                .execute(
                    "INSERT INTO sync_invoices (tax_code, invoice_type, invoice_key, invoice_date, summary_json)
                     VALUES (?1, 1, ?2, '2026-12-20', x'00')",
                    [TAX, key],
                )
                .unwrap();
        }
        // "a" có XML, "b" cơ quan thuế không có XML nên chỉ có chi tiết.
        let detail = Some(json!({ "tdlap": "2026-12-20T01:00:00Z", "shdon": 1 }));
        invoices
            .save_invoice_detail(TAX, 1, "a", &detail, &Some("<x/>".into()))
            .unwrap();
        invoices.save_invoice_detail(TAX, 1, "b", &detail, &None).unwrap();

        let web = Arc::new(FakeWeb::default());
        let worker = TaxSyncWorker::new(
            db.clone(),
            dir.join("invoices"),
            Arc::new(Stub),
            Arc::new(Stub),
            TaxSyncWorkerConfig::new(SyncSettings::default()),
        )
        .unwrap()
        .with_web_uploader(web.clone());
        let upload = || worker.upload_once(CancellationToken::new());

        // Người dùng đang tự đồng bộ trên web: chờ lượt sau, không gửi trùng.
        web.manual.store(true, Ordering::SeqCst);
        assert!(upload().await.unwrap());
        assert!(web.saved.lock().unwrap().is_empty());
        web.manual.store(false, Ordering::SeqCst);

        // Web lưu lỗi: giữ hóa đơn lại để đẩy tiếp.
        web.fail.store(true, Ordering::SeqCst);
        assert!(upload().await.unwrap());
        assert_eq!(invoices.get_invoice_counts().unwrap().failed_upload, 2);
        web.fail.store(false, Ordering::SeqCst);

        // Web báo đã lưu: ghi trạng thái cho cả hóa đơn không có XML.
        assert!(!upload().await.unwrap());
        let counts = invoices.get_invoice_counts().unwrap();
        assert_eq!((counts.pending_upload, counts.failed_upload), (0, 0));
        {
            let saved = web.saved.lock().unwrap();
            assert_eq!(saved.len(), 1);
            let data = saved[0]["data"].as_array().unwrap();
            assert_eq!(data.len(), 2);
            assert_eq!(data[0]["outOrIn"], 1);
            assert_eq!(data[0]["xml"], STANDARD.encode("<x/>"));
            assert_eq!(data[1]["xml"], Value::Null);
        }

        std::fs::remove_dir_all(dir).unwrap();
    }

    const FUTURE: &str = "2999-01-01T00:00:00Z";

    /// Tài khoản vaShop đẩy thẳng lên `url`, có sẵn một hóa đơn chờ đẩy.
    fn app_upload_fixture(url: &str) -> (PathBuf, Database, InvoiceDatabase, TaxSyncWorker) {
        let dir = std::env::temp_dir().join(format!("vaone-401-{}", uuid::Uuid::new_v4()));
        let db = Database::new(dir.join("test.sqlite3")).unwrap();
        db.connect()
            .unwrap()
            .execute(
                "INSERT INTO tax_accounts (tax_code, username, password_key, start_date, auto_sync,
                    type_app, tenant_id, url_api, token, token_expires_at,
                    app_token, app_refresh_token, app_token_expires_at)
                 VALUES ('A', 'u', 'k', '2026-12-01', 1, 'vaShop', 't', ?1, 'old', ?2,
                    'old', 'refresh', ?2)",
                [url, FUTURE],
            )
            .unwrap();
        let invoices = InvoiceDatabase::for_tax_code(dir.join("invoices"), "A").unwrap();
        invoices.ensure_sync_day("A", 1, "2026-12-20").unwrap();
        invoices
            .connect()
            .unwrap()
            .execute(
                "INSERT INTO sync_invoices (tax_code, invoice_type, invoice_key, invoice_date, summary_json)
                 VALUES ('A', 1, 'a', '2026-12-20', x'00')",
                [],
            )
            .unwrap();
        let detail = Some(json!({ "tdlap": "2026-12-20T01:00:00Z", "shdon": 1 }));
        invoices.save_invoice_detail("A", 1, "a", &detail, &None).unwrap();
        let worker = TaxSyncWorker::new(
            db.clone(),
            dir.join("invoices"),
            Arc::new(Stub),
            Arc::new(Stub),
            TaxSyncWorkerConfig::new(SyncSettings {
                upload_delay_ms: 0,
                ..Default::default()
            }),
        )
        .unwrap();
        (dir, db, invoices, worker)
    }

    fn set_app_token(db: &Database, token: &str) {
        db.connect()
            .unwrap()
            .execute("UPDATE tax_accounts SET app_token = ?1", [token])
            .unwrap();
    }

    #[tokio::test]
    async fn rejected_app_token_is_replaced_and_batch_resent() {
        // Đường dẫn DB chỉ có sau khi dựng fixture nên trao cho máy chủ sau.
        let shared: Arc<Mutex<Option<Database>>> = Default::default();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let url = crate::test_http::serve({
            let (shared, calls) = (shared.clone(), calls.clone());
            move |head| {
                let fresh = head.contains("bearer new");
                calls.lock().unwrap().push(fresh);
                if fresh {
                    return (200, "{}");
                }
                // Luồng khác vừa lưu token mới trong lúc token cũ bị từ chối.
                set_app_token(shared.lock().unwrap().as_ref().unwrap(), "new");
                (401, "")
            }
        });
        let (dir, db, invoices, worker) = app_upload_fixture(&url);
        *shared.lock().unwrap() = Some(db);

        assert!(!worker.upload_once(CancellationToken::new()).await.unwrap());
        assert_eq!(*calls.lock().unwrap(), [false, true]);
        let counts = invoices.get_invoice_counts().unwrap();
        assert_eq!((counts.pending_upload, counts.failed_upload), (0, 0));

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejected_token_is_dropped_once_and_newer_token_is_kept() {
        let (dir, db, _invoices, worker) = app_upload_fixture("");
        let after = |kind, rejected| worker.account_after_rejection(kind, "A", rejected).unwrap();

        // Token ứng dụng: bỏ access token, giữ refresh token.
        let account = after(TokenKind::App, "old").unwrap();
        assert_eq!(account.app_token, None);
        assert_eq!(account.app_refresh_token.as_deref(), Some("refresh"));
        assert_eq!(account.token.as_deref(), Some("old"));

        // Token vừa cấp cũng bị từ chối: không xin lại ngay, giữ nguyên token.
        set_app_token(&db, "new");
        assert!(after(TokenKind::App, "new").is_none());
        assert_eq!(db.get_tax_account("A").unwrap().app_token.as_deref(), Some("new"));

        // Luồng khác đã có token mới hơn: dùng luôn, không xóa.
        let account = after(TokenKind::App, "old").unwrap();
        assert_eq!(account.app_token.as_deref(), Some("new"));

        // Token cơ quan thuế tính riêng; tài khoản bị khóa thì không đăng nhập.
        db.connect()
            .unwrap()
            .execute("UPDATE tax_accounts SET auth_blocked = 1", [])
            .unwrap();
        assert!(after(TokenKind::Tax, "old").is_none());
        db.connect()
            .unwrap()
            .execute("UPDATE tax_accounts SET auth_blocked = 0", [])
            .unwrap();
        assert_eq!(after(TokenKind::Tax, "old").unwrap().token, None);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn upload_progress_reports_types_and_dates_of_batch() {
        #[derive(Default)]
        struct Recorder(Mutex<Vec<TaskProgress>>);
        impl SyncObserver for Recorder {
            fn on_progress(&self, progress: TaskProgress) {
                self.0.lock().unwrap().push(progress);
            }
            fn on_notification(&self, _tax_accounts: &Vec<TaxAccount>) {}
        }
        let item = |invoice_type: u8, tdlap: &str| InvoiceUpload {
            tax_code: "0101234567".into(),
            invoice_key: tdlap.into(),
            invoice_type,
            invoice: json!({ "tdlap": tdlap }),
            xml_data: None,
        };
        // 17:00Z đã sang ngày hôm sau theo giờ Việt Nam.
        let mixed = [
            item(2, "2026-12-20T17:00:00Z"),
            item(1, "2026-12-18T17:00:00Z"),
            item(2, "2026-12-19T17:00:00Z"),
        ];
        let recorder = Recorder::default();
        for batch in [&mixed[..], &mixed[..1]] {
            report_upload_progress(
                &recorder, "0101234567", 1, batch, TaskStatus::Running, 0, 3, "", None, None,
            );
        }

        let seen = recorder.0.lock().unwrap();
        assert_eq!(seen[0].invoice_types, vec![1, 2]);
        assert_eq!(seen[0].invoice_date.as_deref(), Some("2026-12-19"));
        assert_eq!(seen[0].invoice_date_to.as_deref(), Some("2026-12-21"));
        assert_eq!(seen[1].invoice_types, vec![2]);
        assert_eq!(seen[1].invoice_date.as_deref(), Some("2026-12-21"));
        assert_eq!(seen[1].invoice_date_to, None);
    }
}
