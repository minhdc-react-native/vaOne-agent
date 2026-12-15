mod api;
mod auth;
mod commands;
mod models;
mod services;
mod state;
mod utils;
mod window_config;
use crate::api::http::wait;
use crate::models::system::AppState;
use crate::services::progress_store::ProgressStore;
use crate::services::tct::tax_sync_adapter::{ConsoleSyncObserver, LocalCaptchaSolver};
use crate::services::update::check_update_on_startup;
use crate::services::worker_manage::TaxSyncWorkerManager;
use crate::state::{APP_STATE, MAIN_READY, SYNC_MENU};
use crate::state::{CURRENT_ROUTE, ONLINE_MENU};
use crate::utils::public::navigate_to_route;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    App, Listener, Manager,
};
use tauri_plugin_notification::NotificationExt;
use vaone_tax_sync::database::Database;
use vaone_tax_sync::db::invoice_database::InvoiceDatabaseManager;
use vaone_tax_sync::worker::TaxSyncWorkerConfig;
use vaone_tax_sync::TaxSyncWorker;

const LINE_TEXT: &str = "------------------------------";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|_, _, _| {
            println!("Application is already running.");
        }))
        // Splash được tạo ẩn (tauri.conf.json: visible=false) và chỉ hiện khi
        // splash.html đã load xong (kể cả logo), tránh nháy màn hình trắng.
        .on_page_load(|webview, payload| {
            if webview.label() == "splash"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
            {
                show_splash(webview.app_handle(), "page-load");
            }
        })
        // INIT APP
        .setup(|app| {
            #[cfg(target_os = "windows")]
            {
                let pdfium_path = get_pdfium_path(&app)?;

                println!("PDFium: {}", pdfium_path.display());
                println!("Exists: {}", pdfium_path.exists());
                printer_core::init_pdfium(pdfium_path);
            }
            let window = app.get_webview_window("main").unwrap();
            let window_clone = window.clone();
            let _ = window_clone.hide();
            let online = MenuItem::with_id(
                app,
                "online",
                "○ Chưa kết nối nguồn hóa đơn",
                true,
                None::<&str>,
            )?;
            let _ = ONLINE_MENU.set(online.clone());

            let sync = MenuItem::with_id(app, "sync", LINE_TEXT, false, None::<&str>)?;

            let _ = SYNC_MENU.set(sync.clone());

            let check_update =
                MenuItem::with_id(app, "update", "Kiểm tra phiên bản", true, None::<&str>)?;

            // Menu Tổng cục thuế
            let tax_menu = MenuItem::with_id(
                app,
                "tax_config",
                "Cấu hình kết nối tổng cục thuế",
                true,
                None::<&str>,
            )?;

            let settings = MenuItem::with_id(app, "settings", "Cài đặt", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Thoát ứng dụng", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[
                    &online,
                    &sync,
                    &tax_menu,
                    // &separator,
                    &settings,
                    &check_update,
                    &separator,
                    &quit,
                ],
            )?;

            let _tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("vaOne plugin")
                .build(app)?;

            crate::state::APP_HANDLE
                .set(app.handle().clone())
                .expect("APP_HANDLE already initialized");

            // Đăng ký listener "main-ready" NGAY ĐẦU setup: webview "main" được Tauri
            // tạo trước khi closure setup chạy, nên phải có listener trước khi
            // frontend kịp phát event.
            let ready_handle = app.handle().clone();
            app.handle().once("main-ready", move |_| {
                finish_startup(&ready_handle, "main-ready");
            });

            // Dự phòng: nếu event page-load của splash không tới (hoặc tới chậm)
            // thì vẫn hiện splash sau SPLASH_SHOW_FALLBACK.
            let splash_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SPLASH_SHOW_FALLBACK).await;
                show_splash(&splash_handle, "fallback");
            });

            // Dự phòng: frontend lỗi hoặc mount chậm thì vẫn đóng splash sau timeout.
            let timeout_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SPLASH_TIMEOUT).await;
                finish_startup(&timeout_handle, "timeout");
            });

            CURRENT_ROUTE.set(Mutex::new(String::new())).ok();

            APP_STATE
                .set(std::sync::Mutex::new(AppState::default()))
                .unwrap();

            crate::state::init_ws_state();

            let start = std::time::Instant::now();

            println!("[STARTUP] Before local server spawn");

            tauri::async_runtime::spawn(async {
                println!("[SERVER] Task started");

                if let Err(e) = services::local_server::start().await {
                    eprintln!("[SERVER] Error: {e}");
                }

                println!("[SERVER] Task stopped");
            });

            println!("[STARTUP] After local server spawn: {:?}", start.elapsed());

            app.notification().on_action(|event| {
                // Chỉ xử lý khi người dùng nhấn vào notification.
                if event.action_id() != "tap" {
                    return;
                }

                let Some(notification) = event.notification() else {
                    return;
                };

                match notification.id() {
                    1001 => {
                        let _ = navigate_to_route("/tax-config");
                    }
                    _ => {}
                }
            })?;
            println!("[STARTUP] Before database connect");
            // khởi tạo dữ liệu SQLite
            let app_data_dir = app.path().app_data_dir()?;

            std::fs::create_dir_all(&app_data_dir)?;

            let db_path = app_data_dir.join("tax-sync.sqlite3");
            println!("Tax sync database: {}", db_path.display());
            let db = Database::new(db_path).map_err(|e| std::io::Error::other(e.to_string()))?;

            let invoice_db_manager = InvoiceDatabaseManager::new(app_data_dir.join("invoices"));

            app.manage(db.clone());
            app.manage(invoice_db_manager);

            println!("[STARTUP] After database connect: {:?}", start.elapsed());

            let captcha_solver = Arc::new(LocalCaptchaSolver);

            let sync_observer = Arc::new(ConsoleSyncObserver);
            println!("[STARTUP] Before workder create");
            let worker = Arc::new(TaxSyncWorker::new(
                db,
                app_data_dir.join("invoices"),
                captcha_solver,
                sync_observer,
                TaxSyncWorkerConfig::new(),
            )?);

            let worker_manager = TaxSyncWorkerManager::new(worker);

            // // Tự chạy khi ứng dụng khởi động
            // worker_manager.start().map_err(std::io::Error::other)?;

            app.manage(worker_manager);

            app.manage(ProgressStore::default());
            println!("[STARTUP] After worker create: {:?}", start.elapsed());

            // Nếu "main-ready" đến trước khi worker được manage thì lúc đó
            // finish_startup chưa start được worker: start bù ở đây.
            // manager.start() idempotent nên gọi lại cũng không sao.
            if MAIN_READY.load(Ordering::SeqCst) {
                start_worker(app.handle());
            }

            Ok(())
        })
        // HANDLE MENU CLICK
        .on_menu_event(|app, event| match event.id.as_ref() {
            "online" => {
                let _ = navigate_to_route("/login");
            }
            "sync" => {
                let _ = navigate_to_route("/get-invoices");
            }
            "update" => {
                let _ = check_update_on_startup(app.clone(), Some(false));
            }
            "report" => {
                let _ = navigate_to_route("/report");
            }
            "tax_config" => {
                let _ = navigate_to_route("/tax-config");
            }
            "settings" => {
                let _ = navigate_to_route("/settings");
            }
            "quit" => {
                let _ = navigate_to_route("/quit");
            }
            _ => {}
        })
        // REGISTER COMMAND
        .invoke_handler(tauri::generate_handler![
            commands::system::quit_app,
            commands::system::get_agent_info,
            commands::system::set_current_route,
            commands::system::connect_invoice,
            commands::api_command::http_get,
            commands::api_command::http_post,
            commands::system::page_ready,
            commands::system::call_emit_event,
            commands::pdf::render_pdf,
            commands::invoice::get_sync_state,
            commands::invoice::start_invoice_tct_sync,
            commands::invoice::start_save_invoice_sync,
            commands::invoice::start_m_invoice_sync,
            commands::system::captcha_train,
            commands::system::captcha_predict,
            commands::system::open_modal_window,
            commands::system::sync_current_progress,
            commands::system::get_report_template,
            commands::system::install_update,
            commands::system::check_update,
            commands::tax_accounts::get_tax_accounts,
            commands::tax_accounts::create_tax_account,
            commands::tax_accounts::update_tax_account,
            commands::tax_accounts::update_auto_sync,
            commands::tax_accounts::delete_tax_account,
            commands::tax_accounts::check_tax_application_login,
            commands::tax_accounts::check_app_login,
            commands::tax_accounts::app_logout_all,
            commands::sync_invoices::get_invoice_stats,
            commands::sync_invoices::get_sync_days,
            commands::sync_invoices::get_sync_invoices,
            commands::sync_invoices::reset_sync_status,
            commands::sync_invoices::start_tax_sync_worker,
            commands::sync_invoices::stop_tax_sync_worker,
            commands::sync_invoices::is_tax_sync_worker_running
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Thời gian tối đa giữ splash nếu frontend không phát "main-ready".
const SPLASH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

/// Thời gian tối thiểu splash hiển thị (tính từ lúc splash thực sự hiện),
/// để splash không chỉ "nháy" một cái khi app khởi động nhanh.
const SPLASH_MIN_DURATION: std::time::Duration = std::time::Duration::from_secs(3);

/// Thời điểm splash được hiện lần đầu.
static SPLASH_SHOWN_AT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Đã bắt đầu đóng splash: không hiện lại nữa.
static SPLASH_CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Hiện splash (chỉ lần đầu có tác dụng) và ghi lại thời điểm hiện.
fn show_splash(app: &tauri::AppHandle, reason: &str) {
    if SPLASH_CLOSING.load(Ordering::SeqCst) || SPLASH_SHOWN_AT.get().is_some() {
        return;
    }
    if let Some(splash) = app.get_webview_window("splash") {
        if splash.show().is_ok() {
            let _ = SPLASH_SHOWN_AT.set(std::time::Instant::now());
            println!("[STARTUP] Show splash by: {reason}");
        }
    }
}

/// Đóng splash khi đã hiển thị đủ SPLASH_MIN_DURATION.
fn close_splash_after_min_duration(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Splash có thể chưa kịp hiện (page-load chưa xong): chờ tối đa tới khi
        // fallback chắc chắn đã chạy.
        let wait_until = std::time::Instant::now() + SPLASH_SHOW_FALLBACK * 2;
        while SPLASH_SHOWN_AT.get().is_none() && std::time::Instant::now() < wait_until {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        if let Some(shown_at) = SPLASH_SHOWN_AT.get() {
            let remaining = SPLASH_MIN_DURATION.saturating_sub(shown_at.elapsed());
            tokio::time::sleep(remaining).await;
        }
        SPLASH_CLOSING.store(true, Ordering::SeqCst);
        if let Some(splash) = app.get_webview_window("splash") {
            let _ = splash.close();
        }
    });
}

/// Thời gian tối đa chờ splash.html load xong trước khi ép hiện splash.
const SPLASH_SHOW_FALLBACK: std::time::Duration = std::time::Duration::from_millis(500);

/// Kết thúc giai đoạn khởi động: đóng splash và start worker.
/// Được gọi bởi event "main-ready" hoặc bởi timeout dự phòng; chỉ lần gọi
/// đầu tiên có tác dụng.
fn finish_startup(app: &tauri::AppHandle, reason: &str) {
    if MAIN_READY.swap(true, Ordering::SeqCst) {
        return;
    }

    println!("[STARTUP] Finish startup by: {reason}");
    if reason == "timeout" {
        eprintln!(
            "[STARTUP] Không nhận được 'main-ready' sau {:?}, đóng splash dự phòng",
            SPLASH_TIMEOUT
        );
    }

    close_splash_after_min_duration(app.clone());

    //Kiểm tra cập nhật
    check_update_on_startup(app.clone(), Some(true));

    start_worker(app);
}

fn start_worker(app: &tauri::AppHandle) {
    if let Some(manager) = app.try_state::<TaxSyncWorkerManager>() {
        if let Err(e) = manager.start() {
            eprintln!("Failed to start worker: {e}");
        }
    }
}

/// Khoảng cách tối thiểu giữa 2 lần cập nhật menu tiến trình.
/// Mỗi lần set_text/set_enabled là một lượt chờ main thread, nên không
/// cập nhật cho từng hóa đơn.
const PROGRESS_MIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
static PROGRESS_LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub fn progress_bar(done: Option<usize>, total: Option<usize>) {
    if let Some(item) = SYNC_MENU.get() {
        match (done, total) {
            (Some(done), Some(total)) => {
                let done = done.min(total);
                // Luôn cập nhật lúc bắt đầu/kết thúc; ở giữa thì điều tiết.
                let is_edge = done == 0 || done == total;
                {
                    let mut last = PROGRESS_LAST.lock().unwrap_or_else(|e| e.into_inner());
                    let now = std::time::Instant::now();
                    if !is_edge && last.is_some_and(|t| now - t < PROGRESS_MIN_INTERVAL) {
                        return;
                    }
                    *last = Some(now);
                }
                let width = 10;
                let filled = if total == 0 { 0 } else { done * width / total };
                let percent = if total == 0 { 0 } else { done * 100 / total };
                let text = format!(
                    "[{}{}] {}/{} ({}%)",
                    "■".repeat(filled),
                    "□".repeat(width - filled),
                    done,
                    total,
                    percent
                );
                // let text = format!("Tải hóa đơn: {}/{} ({}%)", done, total, percent);
                let _ = item.set_enabled(true);
                let _ = item.set_text(&text);
            }
            _ => {
                let _ = item.set_enabled(false);
                let _ = item.set_text(LINE_TEXT);
            }
        }
    }
}

fn get_pdfium_path(app: &App) -> tauri::Result<PathBuf> {
    #[cfg(debug_assertions)]
    {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("resources");
        path.push("pdfium");
        path.push("pdfium.dll");
        Ok(path)
    }

    #[cfg(not(debug_assertions))]
    {
        app.path().resolve(
            "resources/pdfium/pdfium.dll",
            tauri::path::BaseDirectory::Resource,
        )
    }
}
