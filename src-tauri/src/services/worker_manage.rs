use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{Emitter, Manager};
use tokio_util::sync::CancellationToken;
use vaone_tax_sync::{
    auth::LoginResponse, database::Database, error::TaxSyncError, global_request_queue::SlowedTaxCode,
    models::TaxAccount, settings::SyncSettings, TaxSyncWorker,
};

use crate::commands::system::run_blocking;
use crate::services::{progress_store::ProgressStore, tray_status, web_sync};
use crate::state::APP_HANDLE;

pub struct TaxSyncWorkerManager {
    worker: Arc<TaxSyncWorker>,
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    cancel: Mutex<Option<CancellationToken>>,
    running: Arc<AtomicBool>,
    /// Đang chờ có tài khoản kích hoạt để tự chạy. False: đang chạy, hoặc người
    /// dùng chủ động tạm dừng nên không được tự chạy lại.
    waiting_account: tokio::sync::Mutex<bool>,
}

#[derive(Debug, PartialEq)]
enum Action {
    Start,
    Stop,
    Keep,
}

fn next_action(has_enabled: bool, running: bool, waiting: bool) -> Action {
    match (has_enabled, running) {
        (false, true) => Action::Stop,
        (true, false) if waiting => Action::Start,
        _ => Action::Keep,
    }
}

async fn has_enabled_account(db: &Database) -> Result<bool, String> {
    let db = db.clone();
    run_blocking(move || db.has_enabled_tax_account().map_err(|e| e.to_string())).await
}

impl TaxSyncWorkerManager {
    pub fn new(worker: Arc<TaxSyncWorker>) -> Self {
        Self {
            worker,
            task: Mutex::new(None),
            cancel: Mutex::new(None),
            running: Arc::new(AtomicBool::new(false)),
            waiting_account: tokio::sync::Mutex::new(true),
        }
    }

    /// Gọi khi mở ứng dụng và mỗi khi tài khoản thay đổi: không còn tài khoản nào
    /// kích hoạt thì dừng, có lại thì chạy.
    pub async fn follow_accounts(&self, db: &Database) -> Result<(), String> {
        let mut waiting = self.waiting_account.lock().await;
        let has_enabled = has_enabled_account(db).await?;
        let action = next_action(has_enabled, self.is_running(), *waiting);
        *waiting = !has_enabled;
        match action {
            Action::Start => self.start(),
            Action::Stop => self.stop_and_wait().await,
            Action::Keep => Ok(()),
        }
    }

    /// Người dùng bấm chạy.
    pub async fn resume(&self, db: &Database) -> Result<(), String> {
        let mut waiting = self.waiting_account.lock().await;
        if !has_enabled_account(db).await? {
            return Err("Chưa có tài khoản thuế nào được kích hoạt".into());
        }
        *waiting = false;
        self.start()
    }

    /// Người dùng bấm tạm dừng.
    pub async fn pause(&self) -> Result<(), String> {
        let mut waiting = self.waiting_account.lock().await;
        *waiting = false;
        self.stop_and_wait().await
    }

    fn start(&self) -> Result<(), String> {
        let mut task = self.task.lock().map_err(|e| e.to_string())?;

        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }

        let cancel = CancellationToken::new();
        let worker = Arc::clone(&self.worker);
        let running = Arc::clone(&self.running);

        *self.cancel.lock().map_err(|e| e.to_string())? = Some(cancel.clone());

        self.running.store(true, Ordering::SeqCst);

        *task = Some(tauri::async_runtime::spawn(async move {
            worker.run_workers(cancel).await;
            running.store(false, Ordering::SeqCst);
        }));
        drop(task);
        notify_status(true);

        Ok(())
    }

    /// Chỉ gửi tín hiệu dừng, không chờ worker kết thúc.
    pub fn stop(&self) -> Result<(), String> {
        if let Some(cancel) = self.cancel.lock().map_err(|e| e.to_string())?.as_ref() {
            cancel.cancel();
        }

        Ok(())
    }

    /// Gửi tín hiệu dừng và chờ tất cả vòng lặp kết thúc.
    async fn stop_and_wait(&self) -> Result<(), String> {
        self.stop()?;

        let task = self.task.lock().map_err(|e| e.to_string())?.take();

        if let Some(task) = task {
            task.await
                .map_err(|e| format!("Worker task kết thúc bất thường: {e}"))?;
        }

        self.running.store(false, Ordering::SeqCst);
        *self.cancel.lock().map_err(|e| e.to_string())? = None;
        notify_status(false);

        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub async fn check_tax_login(
        &self,
        account: &TaxAccount,
        password: &str,
    ) -> Result<LoginResponse, TaxSyncError> {
        self.worker.check_tax_login(account, password).await
    }

    pub fn settings(&self) -> SyncSettings {
        self.worker.settings()
    }

    pub fn slowed_tax_codes(&self) -> Vec<SlowedTaxCode> {
        self.worker.slowed_tax_codes()
    }

    pub fn update_settings(&self, settings: SyncSettings) {
        self.worker.update_settings(settings);
    }

    pub fn notify_upload(&self) {
        self.worker.notify_upload();
    }

    pub fn notify_update(&self) {
        self.worker.notify_update();
    }

    pub fn notify_all(&self) {
        self.worker.notify_update();
        self.worker.notify_upload();
    }
}

/// Báo trạng thái dịch vụ cho mọi cửa sổ và cập nhật icon khay.
fn notify_status(running: bool) {
    let Some(app) = APP_HANDLE.get() else { return };
    if !running {
        // Dịch vụ đã dừng hẳn thì không còn tác vụ nào đang chạy.
        if let Some(store) = app.try_state::<ProgressStore>() {
            store.clear();
        }
    }
    let _ = app.emit("worker-status", running);
    web_sync::service_changed(running);
    tray_status::refresh(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_follows_enabled_accounts_but_respects_a_manual_pause() {
        // Hết tài khoản kích hoạt thì dừng; chưa có thì không chạy.
        assert_eq!(next_action(false, true, false), Action::Stop);
        assert_eq!(next_action(false, false, true), Action::Keep);
        // Có tài khoản kích hoạt trở lại thì chạy.
        assert_eq!(next_action(true, false, true), Action::Start);
        assert_eq!(next_action(true, true, false), Action::Keep);
        // Người dùng đang tạm dừng để sửa tài khoản.
        assert_eq!(next_action(true, false, false), Action::Keep);
    }
}
