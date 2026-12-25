//! Popup nhỏ cạnh icon khay: mở bằng chuột trái, tự ẩn khi mất focus.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Rect, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

pub const POPUP_LABEL: &str = "popup";
const WIDTH: f64 = 312.0;
const HEIGHT: f64 = 366.0;
const MARGIN: f64 = 8.0;

/// Bấm icon khi popup đang mở: popup mất focus và ẩn TRƯỚC khi sự kiện click
/// tới. Bỏ qua click ngay sau lúc ẩn để popup không bật lại.
const REOPEN_GUARD: Duration = Duration::from_millis(300);

static HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static TRAY_RECT: Mutex<Option<Rect>> = Mutex::new(None);

pub fn toggle(app: &AppHandle, rect: Rect) {
    *TRAY_RECT.lock().unwrap_or_else(|e| e.into_inner()) = Some(rect);
    let app = app.clone();
    // Tạo webview ngay trong event handler sẽ bị deadlock trên Windows.
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window(POPUP_LABEL) {
            if window.is_visible().unwrap_or(false) {
                hide(&app);
                return;
            }
            let just_hidden = HIDDEN_AT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
            if !just_hidden {
                show(&window);
            }
        } else if let Err(e) = create(&app) {
            eprintln!("[popup] Không tạo được popup: {e}");
        }
    });
}

/// Tạo ẩn; frontend gọi `popup_ready` khi vẽ xong thì mới hiện, tránh nháy trắng.
fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, POPUP_LABEL, WebviewUrl::App("index.html".into()))
        .title("vaOne plugin")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Focused(false)) {
            hide(&handle);
        }
    });
    Ok(())
}

pub fn show(window: &WebviewWindow) {
    let rect = *TRAY_RECT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(rect) = rect {
        place(window, rect);
    }
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("popup-visible", true);
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(POPUP_LABEL) {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
            *HIDDEN_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            let _ = window.emit("popup-visible", false);
        }
    }
}

/// Đặt popup sát icon: phía trên nếu khay ở nửa dưới màn hình (Windows),
/// phía dưới nếu khay ở nửa trên (macOS). Luôn nằm trong vùng làm việc.
fn place(window: &WebviewWindow, rect: Rect) {
    let tray = rect.position.to_physical::<f64>(1.0);
    let monitor = window
        .monitor_from_point(tray.x, tray.y)
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };

    let scale = monitor.scale_factor();
    let tray = rect.position.to_physical::<f64>(scale);
    let tray_size = rect.size.to_physical::<f64>(scale);
    let area = monitor.work_area();
    let (left, top) = (area.position.x as f64, area.position.y as f64);
    let (right, bottom) = (
        left + area.size.width as f64,
        top + area.size.height as f64,
    );
    let (width, height, margin) = (WIDTH * scale, HEIGHT * scale, MARGIN * scale);

    let x = tray.x + (tray_size.width - width) / 2.0;
    let screen_middle = monitor.position().y as f64 + monitor.size().height as f64 / 2.0;
    let y = if tray.y > screen_middle {
        tray.y - height - margin
    } else {
        tray.y + tray_size.height + margin / 2.0
    };
    let clamp = |v: f64, min: f64, max: f64| v.min(max).max(min);

    let _ = window.set_position(PhysicalPosition::new(
        clamp(x, left + margin, right - width - margin),
        clamp(y, top + margin / 2.0, bottom - height - margin),
    ));
    let _ = window.set_size(LogicalSize::new(WIDTH, HEIGHT));
}
