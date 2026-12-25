use crate::models::system::AgentInfo;
use crate::models::system::{Login, UpdateAvailablePayload};
use crate::services::other_invoice::web_receive;
use crate::services::popup;
use crate::services::progress_store::ProgressStore;
use crate::services::update::check_update_on_startup;
use crate::services::update::{self, update_in_place};
use crate::state::APP_HANDLE;
use crate::state::APP_STATE;
use crate::state::CURRENT_ROUTE;
use crate::utils::public::navigate_to_route;
use crate::window_config;
use captcha_db::DATABASE_NAME;
use serde::Serialize;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::webview::PageLoadEvent;
use tauri::WebviewUrl;
use tauri::WebviewWindow;
use tauri::WebviewWindowBuilder;
use tauri::{AppHandle, Emitter, State};
use tauri::{LogicalPosition, LogicalSize, Manager, Position, Size};
use vaone_tax_sync::models::TaskProgress;

#[tauri::command]
pub fn set_current_route(route: String) {
    *CURRENT_ROUTE
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap() = route;
}

/// Popup đã vẽ xong lần đầu: hiện lên cạnh icon khay.
#[tauri::command]
pub async fn popup_ready(window: WebviewWindow) {
    if window.label() == popup::POPUP_LABEL {
        popup::show(&window);
    }
}

/// Mở một trang của cửa sổ chính (gọi từ popup).
#[tauri::command]
pub async fn open_main_route(app: AppHandle, route: String) -> Result<(), String> {
    if !matches!(route.as_str(), "/dashboard" | "/tax-config" | "/settings") {
        return Err(format!("Trang không hợp lệ: {route}"));
    }
    popup::hide(&app);
    navigate_to_route(&route);
    Ok(())
}

#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    // crate::state::update_sync_emit(|s| {
    //     s.source = "TCT".to_string();
    //     s.running = false;
    //     s.current_invoice = None;
    // });
    app.exit(0);
}

#[tauri::command]
pub fn call_emit_event(event: String, tenant_id: String, data: Value) -> Result<(), String> {
    crate::state::emit_tenant_event(&event, &tenant_id, &data);

    Ok(())
}

#[tauri::command]
pub fn connect_invoice(login: Login) -> Result<(), String> {
    web_receive::logged_in(&login.source, &login.tax_code, &login.username);
    let app_state = APP_STATE.get().ok_or("APP_STATE chưa được khởi tạo")?;

    let mut state = app_state.lock().map_err(|e| e.to_string())?;

    let tenant = state.tenants.entry(login.tenant_id.clone()).or_default();

    tenant.info_login = Some(login);

    Ok(())
}

#[tauri::command]
pub fn get_agent_info() -> AgentInfo {
    AgentInfo {
        name: "vaOne-Plugin".to_string(),
        version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
    }
}
/// Cửa sổ chính đang ở bố cục chuẩn (không toàn màn hình).
static SHELL_PLACED: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn page_ready(
    window: WebviewWindow,
    name: String,
    show: Option<bool>,
    full_screen: Option<bool>,
) {
    let show = show.unwrap_or(true);
    let full_screen = full_screen.unwrap_or(false);

    // Không unwrap: tên lạ sẽ panic trên main thread và làm sập app.
    let Some((mut width, mut height)) = window_config::get_window_size(&name) else {
        eprintln!("[page_ready] Không có cấu hình kích thước cho cửa sổ: {name}");
        return;
    };

    let is_shell = window_config::is_shell_page(&name);
    // Chuyển giữa các trang trong cửa sổ chính: giữ nguyên vị trí và kích thước.
    let keep_layout = SHELL_PLACED.swap(show && is_shell && !full_screen, Ordering::SeqCst)
        && is_shell
        && !full_screen
        && window.is_visible().unwrap_or(false);

    if show && !keep_layout {
        let _ = window.set_resizable(is_shell || name == "report");
        let _ = window.set_min_size(is_shell.then_some(LogicalSize::new(860.0, 540.0)));

        if let Ok(Some(monitor)) = window.current_monitor() {
            let scale = monitor.scale_factor();
            let work_area = monitor.work_area();

            let work_x = work_area.position.x as f64 / scale;
            let work_y = work_area.position.y as f64 / scale;
            let work_width = work_area.size.width as f64 / scale;
            let work_height = work_area.size.height as f64 / scale;

            if full_screen {
                width = work_width;
                height = work_height;

                let _ = window.set_fullscreen(false);
                let _ = window.set_size(Size::Logical(LogicalSize { width, height }));
                let _ = window.set_position(Position::Logical(LogicalPosition {
                    x: work_x,
                    y: work_y,
                }));
            } else {
                let _ = window.set_fullscreen(false);

                width = width.min(work_width * 0.9);
                height = height.min(work_height * 0.9);

                let _ = window.set_size(Size::Logical(LogicalSize { width, height }));

                let x = work_x + (work_width - width) / 2.0;
                let y = work_y + (work_height - height) / 2.0;

                let _ = window.set_position(Position::Logical(LogicalPosition { x, y }));
            }
        }

        let _ = window.show();
        let _ = window.set_focus();
    } else if !show {
        let _ = window.set_min_size(None::<LogicalSize<f64>>);
        let _ = window.hide();
        let _ = window.set_size(Size::Logical(LogicalSize { width, height }));
    }
}

/// Chạy việc nặng (đĩa, SQLite, CPU) ngoài main thread.
/// Command sync trong Tauri v2 chạy trên main thread -> treo UI và tray.
pub(crate) async fn run_blocking<T, F>(f: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn captcha_train(svg: String, answer: String) -> Result<(), String> {
    run_blocking(move || {
        let path = get_path(DATABASE_NAME)?;

        let mut trainer = captcha_db::Trainer::load(path.clone()).map_err(|e| e.to_string())?;

        trainer.train(&svg, &answer).map_err(|e| e.to_string())?;

        trainer.save(path).map_err(|e| e.to_string())?;

        invalidate_captcha_matcher();

        Ok(())
    })
    .await
}

use captcha_db::{svg::parse_svg, Database, Matcher};

#[tauri::command]
pub async fn captcha_predict(svg: String) -> Result<String, String> {
    run_blocking(move || predict_captcha(&svg)).await
}

#[tauri::command]
pub fn sync_current_progress(app: AppHandle, state: State<'_, ProgressStore>) -> Vec<TaskProgress> {
    let tasks = state.get_running();

    for task in &tasks {
        if let Err(err) = app.emit("tax-sync-progress", task) {
            eprintln!("[tax-sync] Emit progress failed: {err}");
        }
    }

    tasks
}

#[tauri::command]
pub async fn open_modal_window(app: AppHandle, route: String, name: String) -> Result<(), String> {
    let label = format!("modal_screen");
    // let route = format!("/progress-task");

    let (mut width, mut height) = window_config::get_window_size(&name)
        .ok_or_else(|| format!("Không có cấu hình kích thước cho cửa sổ: {name}"))?;

    // Nếu cửa sổ đã tồn tại thì hiện lại và focus.
    if let Some(window) = app.get_webview_window(&label) {
        window.show().map_err(|e| e.to_string())?;
        window.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }

    // Serialize để tạo chuỗi JavaScript an toàn.
    let route_js = serde_json::to_string(&route).map_err(|e| e.to_string())?;

    let init_script = format!("window.location.hash = {};", route_js);

    WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("index.html".into()))
        .title(format!("Modal screen"))
        .inner_size(width, height)
        .resizable(false)
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .center()
        .visible(false)
        .initialization_script(&init_script)
        .on_page_load(|window, payload| {
            if matches!(payload.event(), PageLoadEvent::Finished) {
                // let _ = window.show();
                // let _ = window.set_focus();
            }
        })
        .build()
        .map_err(|e| e.to_string())?;

    Ok(())
}

/// Cache bộ nhận dạng captcha: trước đây mỗi lần giải đều đọc + parse
/// file JSON từ đĩa. Bị xóa khi train để lần sau nạp lại dữ liệu mới.
static CAPTCHA_MATCHER: std::sync::RwLock<Option<std::sync::Arc<Matcher>>> =
    std::sync::RwLock::new(None);

fn captcha_matcher() -> Result<std::sync::Arc<Matcher>, String> {
    if let Some(m) = CAPTCHA_MATCHER
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        return Ok(m.clone());
    }

    let path = get_path(DATABASE_NAME)?;
    let db = Database::load(path).map_err(|e| e.to_string())?;
    let matcher = std::sync::Arc::new(Matcher::new(db));

    *CAPTCHA_MATCHER.write().unwrap_or_else(|e| e.into_inner()) = Some(matcher.clone());

    Ok(matcher)
}

fn invalidate_captcha_matcher() {
    *CAPTCHA_MATCHER.write().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn predict_captcha(svg: &str) -> Result<String, String> {
    let glyphs = parse_svg(svg).map_err(|e| e.to_string())?;
    let matcher = captcha_matcher()?;

    Ok(matcher.recognize(&glyphs))
}

fn get_path(db_name: &str) -> Result<std::path::PathBuf, String> {
    let app = APP_HANDLE
        .get()
        .ok_or_else(|| "AppHandle chưa được khởi tạo".to_string())?;

    let mut path = app.path().app_data_dir().map_err(|e| e.to_string())?;

    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;

    path.push(db_name);

    Ok(path)
}

#[tauri::command]
pub async fn get_report_template(app: AppHandle) -> Result<serde_json::Value, String> {
    let resource_dir = app.path().resource_dir().map_err(|e| e.to_string())?;

    let path = resource_dir.join("resources/report-template.json");

    run_blocking(move || {
        let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        serde_json::from_str(&content).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    update_in_place(app).await.map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn fetch_update(app: AppHandle) -> Result<Option<UpdateAvailablePayload>, String> {
    update::fetch_update(&app)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn check_update(app: AppHandle, silent: Option<bool>) {
    check_update_on_startup(app, silent);
}
