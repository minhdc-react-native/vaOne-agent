use serde::Deserialize;
use tauri::State;
use vaone_tax_sync::{
    auth::{ApplicationLoginResponse, LoginResponse, TaxAuthService, TypeApp},
    database::Database,
    db::invoice_database::InvoiceDatabaseManager,
    error::TaxSyncError,
    models::{TaxAccount, TaxAccountInput},
    secret_store::SecretStore,
};

use crate::{
    commands::system::run_blocking,
    services::{web_sync, worker_manage::TaxSyncWorkerManager},
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckTaxLoginInput {
    pub account: TaxAccount,

    // Mật khẩu lấy trực tiếp từ form khi thêm mới.
    pub tax_password: Option<String>,
    pub app_password: Option<String>,
}

#[tauri::command]
pub async fn get_tax_accounts(
    db: State<'_, Database>,
) -> Result<Vec<vaone_tax_sync::models::TaxAccount>, String> {
    let db = db.inner().clone();
    run_blocking(move || db.get_tax_accounts().map_err(|e| e.to_string())).await
}

/// Tài khoản đã lưu xong nên lỗi ở đây chỉ ghi log.
async fn follow_accounts(manager: &TaxSyncWorkerManager, db: &Database) {
    web_sync::reload_custom_origins(db);
    if let Err(e) = manager.follow_accounts(db).await {
        eprintln!("[tax-sync] Không cập nhật được trạng thái dịch vụ: {e}");
    }
}

#[tauri::command]
pub async fn create_tax_account(
    input: TaxAccountInput,
    db: tauri::State<'_, Database>,
    invoice_manager: tauri::State<'_, InvoiceDatabaseManager>,
    manager: State<'_, TaxSyncWorkerManager>,
) -> std::result::Result<TaxAccount, String> {
    let account_db = db.inner().clone();
    let db = db.inner().clone();
    let invoice_manager = invoice_manager.inner().clone();
    let new_tax_code = input.tax_code.trim().to_string();

    let result = run_blocking(move || {
        let tax_code = input.tax_code.trim().to_string();

        // Tạo database hóa đơn trước.
        invoice_manager
            .initialize_tax_code(&tax_code)
            .map_err(|e| e.to_string())?;

        // Sau đó tạo tài khoản trên database chính.
        match db.create_tax_account(&input) {
            Ok(account) => Ok(account),
            Err(error) => {
                // Có thể dọn file vừa tạo nếu việc tạo tài khoản thất bại.
                if let Err(cleanup_error) = invoice_manager.delete_tax_code(&tax_code) {
                    eprintln!("[tax-sync] Không thể dọn database hóa đơn: {cleanup_error}");
                }

                Err(error.to_string())
            }
        }
    })
    .await;
    web_sync::notify_changed(&new_tax_code);
    follow_accounts(&manager, &account_db).await;
    result
}

#[tauri::command]
pub async fn update_tax_account(
    db: State<'_, Database>,
    manager: State<'_, TaxSyncWorkerManager>,
    tax_code: String,
    input: TaxAccountInput,
) -> Result<TaxAccount, String> {
    let should_notify_upload = input.auto_sync;
    let should_logout = !should_notify_upload || !input.enabled;

    let account = db
        .update_tax_account(&tax_code, &input)
        .map_err(|e| e.to_string())?;
    web_sync::notify_changed(&tax_code);
    follow_accounts(&manager, &db).await;

    if should_logout {
        app_logout(account.clone(), db.inner().clone()).await?;
    }

    if should_notify_upload {
        manager.notify_upload();
    }

    Ok(account)
}

#[tauri::command]
pub async fn update_auto_sync(
    db: State<'_, Database>,
    manager: State<'_, TaxSyncWorkerManager>,
    tax_code: String,
    enabled: bool,
    auto_sync: bool,
) -> Result<TaxAccount, String> {
    let result = db
        .update_auto_sync(&tax_code, &enabled, &auto_sync)
        .map_err(|e| e.to_string())?;
    web_sync::notify_changed(&tax_code);
    follow_accounts(&manager, &db).await;
    if enabled && auto_sync {
        // Vừa bật: đẩy ngay hóa đơn đang chờ, không đợi hóa đơn mới.
        manager.notify_upload();
    }

    let should_logout = !auto_sync || !enabled;

    if should_logout {
        app_logout(result.clone(), db.inner().clone()).await?;
    }

    Ok(result)
}

#[tauri::command]
pub async fn app_logout_all(db: State<'_, Database>) -> Result<(), String> {
    let accounts = db
        .get_enabled_tax_accounts(false, false)
        .map_err(|e| e.to_string())?;

    for account in accounts {
        app_logout(account, db.inner().clone())
            .await
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

async fn app_logout(account: TaxAccount, db: Database) -> Result<(), String> {
    let auth = TaxAuthService::new().map_err(|e| e.to_string())?;

    auth.logout_application(&account)
        .await
        .map_err(|e| format!("Đăng xuất ứng dụng thất bại: {e}"))?;

    db.update_application_logout(&account.tax_code)
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
pub async fn delete_tax_account(
    db: State<'_, Database>,
    invoice_manager: State<'_, InvoiceDatabaseManager>,
    manager: State<'_, TaxSyncWorkerManager>,
    tax_code: String,
) -> Result<(), String> {
    let account_db = db.inner().clone();
    let db = db.inner().clone();
    let invoice_manager = invoice_manager.inner().clone();
    let deleted_tax_code = tax_code.clone();

    let result = run_blocking(move || {
        // 1. Xóa tài khoản trong database chính.
        db.delete_tax_account(&tax_code)
            .map_err(|e| e.to_string())?;

        // 2. Xóa database hóa đơn riêng của mã số thuế.
        invoice_manager.delete_tax_code(&tax_code).map_err(|e| {
            eprintln!(
                "[tax-sync] Đã xóa tài khoản {}, nhưng không xóa được database hóa đơn: {}",
                tax_code, e
            );
            e.to_string()
        })?;

        Ok(())
    })
    .await;
    web_sync::notify_changed(&deleted_tax_code);
    follow_accounts(&manager, &account_db).await;
    result
}

#[tauri::command]
pub async fn check_tax_application_login(
    input: CheckTaxLoginInput,
    manager: State<'_, TaxSyncWorkerManager>,
) -> Result<LoginResponse, String> {
    let store = SecretStore::new();
    let auth = TaxAuthService::new().map_err(|e| e.to_string())?;
    let account = &input.account;

    // 1. Lấy mật khẩu cơ quan thuế:
    // Ưu tiên mật khẩu nhập trên form, nếu không có thì đọc SecretStore.
    let tax_password = match input.tax_password {
        Some(password) if !password.trim().is_empty() => password,
        _ => store.get_secret(&account.password_key).map_err(|e| {
            format!("Không lấy được mật khẩu cơ quan thuế. Vui lòng nhập lại mật khẩu: {e}")
        })?,
    };

    // 2. Đăng nhập cơ quan thuế qua hàng đợi chung, tự nhận diện captcha.
    let token = manager
        .check_tax_login(account, &tax_password)
        .await
        .map_err(|e| match e {
            TaxSyncError::RateLimited {
                retry_after_secs, ..
            } => format!(
                "Cơ quan thuế đang tạm chặn mã số thuế này. Vui lòng thử lại sau {retry_after_secs} giây."
            ),
            e => format!("Đăng nhập cơ quan thuế thất bại: {e}"),
        })?;

    // 3. Chỉ kiểm tra đăng nhập ứng dụng khi bật auto_sync.
    if account.auto_sync {
        // 3. Lấy mật khẩu ứng dụng:
        // Ưu tiên mật khẩu nhập trên form, nếu không có thì đọc SecretStore.
        let app_password = match input.app_password {
            Some(password) if !password.trim().is_empty() => password,
            _ => {
                let key = account
                    .pass_app_key
                    .as_deref()
                    .filter(|key| !key.trim().is_empty())
                    .ok_or_else(|| {
                        "Chưa có mật khẩu ứng dụng. Vui lòng nhập mật khẩu để kiểm tra.".to_string()
                    })?;

                store.get_secret(key).map_err(|e| {
                    format!("Không lấy được mật khẩu ứng dụng. Vui lòng nhập lại mật khẩu: {e}")
                })?
            }
        };
        let type_app = TypeApp::try_from(account.type_app.as_str()).map_err(|e| e.to_string())?;
        // 4. Kiểm tra đăng nhập vaOnline hoặc vaOne.
        auth.check_application_login(account, &app_password, &type_app)
            .await
            .map_err(|e| format!("Đăng nhập ứng dụng thất bại: {e}"))?;
    }
    Ok(token)
}

#[tauri::command]
pub async fn check_app_login(
    input: CheckTaxLoginInput,
) -> Result<ApplicationLoginResponse, String> {
    let store = SecretStore::new();
    let auth = TaxAuthService::new().map_err(|e| e.to_string())?;
    let account = &input.account;
    // 3. Lấy mật khẩu ứng dụng:
    // Ưu tiên mật khẩu nhập trên form, nếu không có thì đọc SecretStore.
    let app_password = match input.app_password {
        Some(password) if !password.trim().is_empty() => password,
        _ => {
            let key = account
                .pass_app_key
                .as_deref()
                .filter(|key| !key.trim().is_empty())
                .ok_or_else(|| {
                    "Chưa có mật khẩu ứng dụng. Vui lòng nhập mật khẩu để kiểm tra.".to_string()
                })?;

            store.get_secret(key).map_err(|e| {
                format!("Không lấy được mật khẩu ứng dụng. Vui lòng nhập lại mật khẩu: {e}")
            })?
        }
    };
    let type_app = TypeApp::try_from(account.type_app.as_str()).map_err(|e| e.to_string())?;
    // 4. Kiểm tra đăng nhập vaOnline hoặc vaOne.
    let result = auth
        .check_application_login(account, &app_password, &type_app)
        .await
        .map_err(|e| format!("Đăng nhập ứng dụng thất bại: {e}"))?;

    Ok(result)
}
