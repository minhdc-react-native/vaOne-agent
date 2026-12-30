//! Danh sách web app đang kết nối và đồng bộ hóa đơn từ bảng điều khiển.

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, State};
use vaone_tax_sync::{
    database::Database,
    models::{InvoiceKey, UnsyncedFilter},
};

use crate::commands::system::run_blocking;
use crate::services::chrome_launcher::{self, WebAddress};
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

/// Các trang web cài riêng được phép kết nối vì đã tạo file mở trên Desktop.
#[tauri::command]
pub async fn get_web_origins(db: State<'_, Database>) -> Result<Vec<String>, String> {
    let db = db.inner().clone();
    run_blocking(move || db.web_origins().map_err(|e| e.to_string())).await
}

/// Không cho trang web này kết nối nữa và ngắt các tab đang mở.
#[tauri::command]
pub async fn remove_web_origin(origin: String, db: State<'_, Database>) -> Result<(), String> {
    let db = db.inner().clone();
    run_blocking(move || {
        db.remove_web_origin(&origin).map_err(|e| e.to_string())?;
        web_sync::reload_custom_origins(&db);
        Ok(())
    })
    .await
}

#[derive(Serialize)]
pub struct BrowserView {
    id: &'static str,
    name: &'static str,
    /// false: chưa chắc trang mở bằng trình duyệt này kết nối được plugin.
    connects: bool,
}

/// Các trình duyệt đang cài mà tạo được file mở web, ưu tiên Chrome.
#[tauri::command]
pub async fn get_launcher_browsers() -> Result<Vec<BrowserView>, String> {
    run_blocking(|| {
        Ok(chrome_launcher::installed_browsers()
            .into_iter()
            .map(|b| BrowserView {
                id: b.id,
                name: b.name,
                // Safari không chặn trang http:// gọi plugin (đã thử với Safari 27).
                connects: b.chromium || b.id == "safari",
            })
            .collect())
    })
    .await
}

/// Tạo trên Desktop file mở trình duyệt vào trang web `http://` cài riêng,
/// đúng loại cho hệ điều hành đang chạy plugin, và cho trang đó kết nối.
/// Trả về tên file vừa tạo.
#[tauri::command]
pub async fn create_chrome_launcher(
    web_url: String,
    app_name: String,
    browser_id: String,
    db: State<'_, Database>,
) -> Result<String, String> {
    let db = db.inner().clone();
    run_blocking(move || {
        if app_name.is_empty() || !app_name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Tên ứng dụng không hợp lệ".to_string());
        }
        let address = WebAddress::parse(&web_url)?;
        let browser = chrome_launcher::installed_browsers()
            .into_iter()
            .find(|b| b.id == browser_id)
            .ok_or("Không tìm thấy trình duyệt đã chọn trên máy này")?;
        let desktop = dirs::desktop_dir().ok_or("Không tìm thấy thư mục Desktop")?;
        let path = chrome_launcher::create(&desktop, &app_name, &address, browser)?;
        db.save_web_origin(&address.origin)
            .map_err(|e| e.to_string())?;
        web_sync::reload_custom_origins(&db);
        Ok(path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default())
    })
    .await
}
