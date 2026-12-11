use tauri::State;
use vaone_tax_sync::{
    database::Database,
    db::invoice_database::InvoiceDatabaseManager,
    models::{InvoiceStats, SyncDay, SyncInvoiceFilters, SyncInvoicePage},
};

use crate::commands::system::run_blocking;
use crate::services::worker_manage::TaxSyncWorkerManager;

// Các command dưới đây đọc/ghi SQLite: chạy async + spawn_blocking để không
// chặn main thread (command sync trong Tauri v2 chạy trên main thread).
#[tauri::command]
pub async fn get_invoice_stats(
    tax_code: String,
    invoice_db_manager: tauri::State<'_, InvoiceDatabaseManager>,
) -> Result<InvoiceStats, String> {
    let manager = invoice_db_manager.inner().clone();
    run_blocking(move || {
        let invoice_db = manager.get(&tax_code).map_err(|e| e.to_string())?;
        invoice_db
            .get_invoice_stats(&tax_code)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_sync_days(
    tax_code: String,
    is_success: Option<bool>,
    invoice_db_manager: tauri::State<'_, InvoiceDatabaseManager>,
) -> std::result::Result<Vec<SyncDay>, String> {
    let manager = invoice_db_manager.inner().clone();
    run_blocking(move || {
        let invoice_db = manager.get(&tax_code).map_err(|e| e.to_string())?;
        invoice_db
            .get_sync_days(&tax_code, is_success)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn get_sync_invoices(
    tax_code: String,
    filters: SyncInvoiceFilters,
    page: u32,
    page_size: u32,
    invoice_db_manager: tauri::State<'_, InvoiceDatabaseManager>,
) -> std::result::Result<SyncInvoicePage, String> {
    let manager = invoice_db_manager.inner().clone();
    run_blocking(move || {
        let invoice_db = manager.get(&tax_code).map_err(|e| e.to_string())?;
        invoice_db
            .get_sync_invoices(&filters, page, page_size)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn reset_sync_status(
    tax_code: String,
    from_date: String,
    to_date: String,
    tax_sync: bool,
    app_sync: bool,
    delete_data: bool,
    invoice_db_manager: tauri::State<'_, InvoiceDatabaseManager>,
    manager: State<'_, TaxSyncWorkerManager>,
) -> std::result::Result<(), String> {
    let db_manager = invoice_db_manager.inner().clone();
    let result = run_blocking(move || {
        let invoice_db = db_manager.get(&tax_code).map_err(|e| e.to_string())?;
        invoice_db
            .reset_sync_status(
                &tax_code,
                &from_date,
                &to_date,
                tax_sync,
                app_sync,
                delete_data,
            )
            .map_err(|e| e.to_string())
    })
    .await;
    if app_sync {
        manager.notify_upload();
    }
    result
}

#[tauri::command]
pub fn start_tax_sync_worker(manager: State<'_, TaxSyncWorkerManager>) -> Result<(), String> {
    manager.start()
}

#[tauri::command]
pub async fn stop_tax_sync_worker(manager: State<'_, TaxSyncWorkerManager>) -> Result<(), String> {
    manager.stop_and_wait().await
}

#[tauri::command]
pub fn is_tax_sync_worker_running(manager: State<'_, TaxSyncWorkerManager>) -> bool {
    manager.is_running()
}
