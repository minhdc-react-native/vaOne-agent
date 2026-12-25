use tauri::Emitter;

use vaone_tax_sync::models::{InvoiceTask, TaskProgress, TaskStatus, TaxAccount};
use vaone_tax_sync::sync::SyncObserver;
use vaone_tax_sync::worker::CaptchaSolver;

use crate::commands::system::predict_captcha;
use crate::services::progress_store::ProgressStore;
use crate::services::{tray_status, web_sync};
use crate::state::APP_HANDLE;
use crate::utils::notification::{show, NotificationType};
use tauri::Manager;

pub struct LocalCaptchaSolver;

impl CaptchaSolver for LocalCaptchaSolver {
    fn solve(&self, svg: &str) -> Result<String, String> {
        // Bộ nhận dạng đã được cache, nên lời gọi đồng bộ ở đây chỉ còn phần tính toán.
        predict_captcha(svg)
    }
}
pub struct ConsoleSyncObserver;

impl SyncObserver for ConsoleSyncObserver {
    fn on_progress(&self, progress: TaskProgress) {
        let task_name = progress.task.label();

        let status = match progress.status {
            TaskStatus::Running => "Đang chạy",
            TaskStatus::Completed => "Hoàn thành",
            TaskStatus::CompletedWithErrors => "Hoàn thành có lỗi",
            TaskStatus::Failed => "Thất bại",
            TaskStatus::Cancelled => "Đã hủy",
        };

        println!(
            "[tax-sync][{}][{}][{}] {}/{:?} - {}",
            progress.tax_code,
            task_name,
            status,
            progress.completed,
            progress.total,
            progress.message,
        );

        if let Some(error) = &progress.error {
            eprintln!(
                "[tax-sync][{}][{}] Lỗi: {}",
                progress.tax_code, task_name, error
            );
        }

        web_sync::notify_changed(&progress.tax_code);

        if let Some(app) = APP_HANDLE.get() {
            // Cập nhật trạng thái hiện tại.
            if app.state::<ProgressStore>().update(progress.clone()) {
                tray_status::refresh(app);
            }
            web_sync::notify_activity(&progress.tax_code);

            // Gửi event realtime.
            if let Err(error) = app.emit("tax-sync-progress", &progress) {
                eprintln!("[tax-sync] Không gửi được progress event: {error}");
            }
        }
    }

    fn on_notification(&self, tax_accounts: &Vec<TaxAccount>) {
        if let Some(app) = APP_HANDLE.get() {
            tray_status::refresh(app);
        }

        let count = tax_accounts.len();

        if count == 0 {
            return;
        }

        let tax_codes = tax_accounts
            .iter()
            .take(3)
            .map(|account| account.tax_code.as_str())
            .collect::<Vec<_>>();

        let mut message = format!(
            "Có {} tài khoản thuế cần kiểm tra:\n{}",
            count,
            tax_codes.join("\n")
        );

        if count > 3 {
            message.push_str(&format!("\n... và {} mã số thuế khác", count - 3));
        }

        match show(NotificationType::TaxConfig.id(), "vaOne Agent", &message) {
            Ok(()) => println!("[notification] Gửi thành công"),
            Err(error) => {
                eprintln!("[notification] Gửi thất bại: {error}");
            }
        }
    }
}
