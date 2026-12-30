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
use crate::state::{APP_STATE, CURRENT_ROUTE, MAIN_READY, WEB_APPS_MENU};
use crate::utils::public::navigate_to_route;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, Listener, Manager,
};
use tauri_plugin_notification::NotificationExt;
use vaone_tax_sync::database::Database;
use vaone_tax_sync::db::invoice_database::InvoiceDatabaseManager;
use vaone_tax_sync::worker::TaxSyncWorkerConfig;
use vaone_tax_sync::TaxSyncWorker;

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
            // Mở lại app khi đang chạy: đưa bảng điều khiển lên thay vì im lặng.
            navigate_to_route("/dashboard");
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
            let web_apps = MenuItem::with_id(
                app,
                "web-apps",
                services::web_sync::menu_text(),
                true,
                None::<&str>,
            )?;
            let _ = WEB_APPS_MENU.set(web_apps.clone());

            let dashboard = MenuItem::with_id(
                app,
                "dashboard",
                "Mở bảng điều khiển",
                true,
                None::<&str>,
            )?;

            let separator = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Thoát ứng dụng", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[
                    &dashboard,
                    &web_apps,
                    &separator,
                    &quit,
                ],
            )?;

            let _tray = TrayIconBuilder::with_id(services::tray_status::TRAY_ID)
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .tooltip("vaOne plugin")
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        rect,
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        services::popup::toggle(tray.app_handle(), rect);
                    }
                })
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

            services::other_invoice::web_receive::load_history(&db);
            services::web_sync::reload_custom_origins(&db);
            app.manage(db.clone());
            app.manage(invoice_db_manager);

            println!("[STARTUP] After database connect: {:?}", start.elapsed());

            // Lỗi đọc cấu hình không được chặn ứng dụng khởi động.
            let sync_settings = db.load_sync_settings().unwrap_or_else(|e| {
                eprintln!("[STARTUP] Không đọc được cấu hình đồng bộ, dùng mặc định: {e}");
                Default::default()
            });

            let captcha_solver = Arc::new(LocalCaptchaSolver);

            let sync_observer = Arc::new(ConsoleSyncObserver);
            println!("[STARTUP] Before workder create");
            let worker = Arc::new(TaxSyncWorker::new(
                db,
                app_data_dir.join("invoices"),
                captcha_solver,
                sync_observer,
                TaxSyncWorkerConfig::new(sync_settings),
            )?
            .with_web_uploader(services::web_sync::hub()));

            let worker_manager = TaxSyncWorkerManager::new(worker);

            // // Tự chạy khi ứng dụng khởi động
            // worker_manager.start().map_err(std::io::Error::other)?;

            app.manage(worker_manager);

            app.manage(ProgressStore::default());
            println!("[STARTUP] After worker create: {:?}", start.elapsed());

            // Nếu "main-ready" đến trước khi worker được manage thì lúc đó
            // finish_startup chưa start được worker: start bù ở đây.
            // Dịch vụ đang chạy thì start_worker không làm gì nên gọi lại cũng không sao.
            if MAIN_READY.load(Ordering::SeqCst) {
                start_worker(app.handle());
            }

            Ok(())
        })
        // HANDLE MENU CLICK
        .on_menu_event(|app, event| match event.id.as_ref() {
            "web-apps" => {
                let _ = navigate_to_route("/web-apps");
            }
            "report" => {
                let _ = navigate_to_route("/report");
            }
            "dashboard" => {
                let _ = navigate_to_route("/dashboard");
            }
            "quit" => {
                let _ = navigate_to_route("/quit");
            }
            _ => {}
        })
        // REGISTER COMMAND
        .invoke_handler(tauri::generate_handler![
            commands::system::quit_app,
            commands::system::popup_ready,
            commands::system::open_main_route,
            commands::overview::get_overview,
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
            commands::invoice::start_supplier_web_sync,
            commands::invoice::get_supplier_syncs,
            commands::invoice::get_supplier_session,
            commands::invoice::cancel_supplier_sync,
            commands::invoice::retry_supplier_sync,
            commands::system::captcha_train,
            commands::system::captcha_predict,
            commands::system::open_modal_window,
            commands::system::sync_current_progress,
            commands::system::get_report_template,
            commands::system::install_update,
            commands::system::fetch_update,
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
            commands::sync_invoices::is_tax_sync_worker_running,
            commands::sync_invoices::get_sync_settings,
            commands::sync_invoices::save_sync_settings,
            commands::web_apps::get_nav_counts,
            commands::web_apps::get_web_apps,
            commands::web_apps::get_unsynced_invoices,
            commands::web_apps::get_unsynced_keys,
            commands::web_apps::sync_invoices_via_web,
            commands::web_apps::get_web_origins,
            commands::web_apps::remove_web_origin,
            commands::web_apps::get_launcher_browsers,
            commands::web_apps::create_chrome_launcher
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
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Some(manager), Some(db)) = (app.try_state::<TaxSyncWorkerManager>(), app.try_state::<Database>()) else {
            return;
        };
        if let Err(e) = manager.follow_accounts(&db).await {
            eprintln!("Failed to start worker: {e}");
        }
        // Không có tài khoản kích hoạt thì icon khay phải là tạm dừng ngay từ đầu.
        services::tray_status::refresh(&app);
    });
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
