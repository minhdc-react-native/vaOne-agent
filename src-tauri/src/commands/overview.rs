use std::collections::BTreeMap;

use chrono::{Duration, Utc};
use serde::Serialize;
use tauri::{AppHandle, State};
use vaone_tax_sync::{
    database::Database,
    db::invoice_database::{InvoiceDatabase, InvoiceDatabaseManager},
    models::InvoiceCounts,
};

use crate::commands::system::run_blocking;
use crate::services::tray_status;

const CHART_DAYS: i64 = 14;

#[derive(Serialize)]
pub struct OverviewAccount {
    tax_code: String,
    name: Option<String>,
    enabled: bool,
    auto_sync: bool,
    type_app: String,
    /// Lần gần nhất dịch vụ xử lý tài khoản (UTC).
    last_scan_at: Option<String>,
    /// Chỉ có giá trị khi tài khoản đã bị khóa đăng nhập, cần người dùng xử lý.
    auth_error: Option<String>,
    app_auth_error: Option<String>,
    counts: InvoiceCounts,
    /// Số hóa đơn theo ngày lập, đủ CHART_DAYS ngày, cũ nhất trước.
    daily: Vec<OverviewDay>,
    /// Không đọc được file dữ liệu của mã số thuế này.
    read_error: Option<String>,
}

#[derive(Serialize)]
pub struct OverviewDay {
    date: String,
    purchase: i64,
    sale: i64,
}

#[derive(Serialize)]
pub struct Overview {
    accounts: Vec<OverviewAccount>,
}

/// Tổng hợp số liệu của mọi mã số thuế (mỗi mã là một file SQLite riêng).
#[tauri::command]
pub async fn get_overview(
    app: AppHandle,
    db: State<'_, Database>,
    invoice_db_manager: State<'_, InvoiceDatabaseManager>,
) -> Result<Overview, String> {
    let db = db.inner().clone();
    let base_dir = invoice_db_manager.base_dir.clone();

    let overview = run_blocking(move || {
        // Ngày hiện tại theo giờ Việt Nam.
        let today = (Utc::now() + Duration::hours(7)).date_naive();
        let empty_days: BTreeMap<String, (i64, i64)> = (0..CHART_DAYS)
            .map(|i| ((today - Duration::days(i)).to_string(), (0, 0)))
            .collect();
        let from_date = (today - Duration::days(CHART_DAYS - 1)).to_string();

        let mut accounts = Vec::new();
        for account in db.get_tax_accounts().map_err(|e| e.to_string())? {
            let mut days = empty_days.clone();
            // Một file lỗi không được làm hỏng cả màn hình Tổng quan.
            let loaded = InvoiceDatabase::open_existing(&base_dir, &account.tax_code)
                .and_then(|d| Ok((d.get_invoice_counts()?, d.get_daily_counts(&from_date)?)));
            let (mut counts, read_error) = match loaded {
                Ok((counts, daily)) => {
                    for (date, invoice_type, count) in daily {
                        if let Some(day) = days.get_mut(&date) {
                            // 1, 3: mua vào; 2, 4: bán ra.
                            if invoice_type % 2 == 1 {
                                day.0 += count;
                            } else {
                                day.1 += count;
                            }
                        }
                    }
                    (counts, None)
                }
                Err(e) => (InvoiceCounts::default(), Some(e.to_string())),
            };
            // Không tự động đồng bộ thì hóa đơn chưa đẩy không phải là việc tồn.
            if !account.auto_sync {
                counts.pending_upload = 0;
                counts.failed_upload = 0;
            }

            let blocked = |is_blocked: bool, error: Option<String>| {
                (account.enabled && is_blocked)
                    .then(|| error.unwrap_or_else(|| "Đăng nhập thất bại".to_string()))
            };
            accounts.push(OverviewAccount {
                auth_error: blocked(account.auth_blocked, account.last_auth_error.clone()),
                app_auth_error: blocked(
                    account.auto_sync && account.app_auth_blocked,
                    account.last_app_auth_error.clone(),
                ),
                tax_code: account.tax_code,
                name: account.note,
                enabled: account.enabled,
                auto_sync: account.auto_sync,
                type_app: account.type_app,
                last_scan_at: account.updated_at,
                counts,
                daily: days
                    .into_iter()
                    .map(|(date, (purchase, sale))| OverviewDay {
                        date,
                        purchase,
                        sale,
                    })
                    .collect(),
                read_error,
            });
        }

        Ok(Overview { accounts })
    })
    .await?;

    tray_status::refresh(&app);
    Ok(overview)
}
