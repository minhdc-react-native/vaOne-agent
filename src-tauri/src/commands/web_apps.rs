//! Danh sách web app đang kết nối và đồng bộ hóa đơn từ bảng điều khiển.

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, State};
use vaone_tax_sync::{
    database::Database,
    models::{InvoiceKey, UnsyncedFilter},
};

use crate::commands::system::run_blocking;
use crate::services::web_sync::{self, hub::WebApp, internal, tray_session, ApiError};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebAppView {
    #[serde(flatten)]
    app: WebApp,
    /// Tên công ty khai báo ở tài khoản thuế.
    name: Option<String>,
    stats: Option<Value>,
    /// Không đọc được số liệu của mã số thuế này.
    error: Option<String>,
}

/// Số hiện trên thanh điều hướng của bảng điều khiển.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NavCounts {
    accounts: usize,
    web_apps: usize,
}

#[tauri::command]
pub async fn get_nav_counts(db: State<'_, Database>) -> Result<NavCounts, String> {
    let db = db.inner().clone();
    run_blocking(move || {
        Ok(NavCounts {
            accounts: db.get_tax_accounts().map_err(|e| e.to_string())?.len(),
            web_apps: web_sync::hub().web_apps().len(),
        })
    })
    .await
}

#[tauri::command]
pub async fn get_web_apps(app: AppHandle) -> Result<Vec<WebAppView>, String> {
    run_blocking(move || {
        let views = web_sync::hub().web_apps().into_iter().map(|web| {
            let session = tray_session(&app, web.tax_code.clone(), web.store_code.clone());
            let (stats, error) = match session.stats() {
                Ok(stats) => (Some(stats), None),
                Err(e) => (None, Some(e.message)),
            };
            let account = session.account().ok().flatten();
            WebAppView {
                app: web,
                name: account.and_then(|a| a.note),
                stats,
                error,
            }
        });
        Ok(views.collect())
    })
    .await
}

#[tauri::command]
pub async fn get_unsynced_invoices(
    app: AppHandle,
    tax_code: String,
    filter: UnsyncedFilter,
    page: u32,
    page_size: u32,
) -> Result<Value, ApiError> {
    run_blocking(move || {
        Ok(tray_session(&app, tax_code, String::new())
            .invoice_db()
            .and_then(|db| {
                db.get_unsynced_invoices(&filter, page, page_size)
                    .map_err(internal)
            })
            .map(|(items, total)| json!({ "items": items, "total": total })))
    })
    .await
    .map_err(internal)?
}

#[tauri::command]
pub async fn get_unsynced_keys(
    app: AppHandle,
    tax_code: String,
    filter: UnsyncedFilter,
) -> Result<Vec<InvoiceKey>, ApiError> {
    run_blocking(move || {
        Ok(tray_session(&app, tax_code, String::new())
            .invoice_db()
            .and_then(|db| db.get_unsynced_keys(&filter).map_err(internal)))
    })
    .await
    .map_err(internal)?
}

/// Đồng bộ một lô hóa đơn: web app đang mở lưu, tray ghi trạng thái.
#[tauri::command]
pub async fn sync_invoices_via_web(
    app: AppHandle,
    tax_code: String,
    store_code: String,
    keys: Vec<InvoiceKey>,
) -> Result<Value, ApiError> {
    tray_session(&app, tax_code, store_code)
        .sync_via_web(keys)
        .await
}
