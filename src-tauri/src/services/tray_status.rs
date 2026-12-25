//! Icon khay đổi theo trạng thái dịch vụ đồng bộ.

use std::sync::Mutex;

use tauri::{image::Image, AppHandle, Manager};
use vaone_tax_sync::database::Database;

use crate::services::progress_store::ProgressStore;
use crate::services::worker_manage::TaxSyncWorkerManager;

pub const TRAY_ID: &str = "main";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayState {
    Ok,
    Syncing,
    Error,
    Paused,
}

static LAST: Mutex<Option<TrayState>> = Mutex::new(None);

/// Tính lại trạng thái và cập nhật icon nếu có thay đổi.
/// Chạy ngoài main thread vì có đọc SQLite.
pub fn refresh(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Giữ khóa tới khi cập nhật xong để các lượt chạy song song không ghi đè lẫn nhau.
        // Main thread không bao giờ lấy khóa này nên không bị deadlock.
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = current_state(&app) else {
            return;
        };
        if *last == Some(state) {
            return;
        }
        if apply(&app, state).is_ok() {
            *last = Some(state);
        }
    });
}

fn current_state(app: &AppHandle) -> Option<TrayState> {
    if !app.try_state::<TaxSyncWorkerManager>()?.is_running() {
        return Some(TrayState::Paused);
    }
    let blocked = app
        .try_state::<Database>()?
        .get_tax_accounts()
        .ok()?
        .iter()
        .any(|a| a.enabled && (a.auth_blocked || (a.auto_sync && a.app_auth_blocked)));
    if blocked {
        return Some(TrayState::Error);
    }
    if app.try_state::<ProgressStore>()?.get_running().is_empty() {
        Some(TrayState::Ok)
    } else {
        Some(TrayState::Syncing)
    }
}

fn apply(app: &AppHandle, state: TrayState) -> tauri::Result<()> {
    let (Some(tray), Some(icon)) = (app.tray_by_id(TRAY_ID), app.default_window_icon()) else {
        return Ok(());
    };
    let (width, height) = (icon.width(), icon.height());
    let rgba = draw(icon.rgba(), width, height, state);
    tray.set_icon(Some(Image::new_owned(rgba, width, height)))?;
    let label = match state {
        TrayState::Ok => "Đang hoạt động",
        TrayState::Syncing => "Đang đồng bộ",
        TrayState::Error => "Có tài khoản lỗi đăng nhập",
        TrayState::Paused => "Đã tạm dừng",
    };
    tray.set_tooltip(Some(format!("vaOne plugin - {label}")))
}

/// Vẽ chấm trạng thái ở góc dưới phải; tạm dừng thì chuyển icon sang xám.
fn draw(source: &[u8], width: u32, height: u32, state: TrayState) -> Vec<u8> {
    let mut rgba = source.to_vec();
    if state == TrayState::Paused {
        for px in rgba.chunks_exact_mut(4) {
            let gray = (px[0] as u32 * 30 + px[1] as u32 * 59 + px[2] as u32 * 11) / 100;
            // Làm nhạt để phân biệt được cả ở kích thước nhỏ.
            let gray = ((gray + 150) / 2) as u8;
            px[..3].copy_from_slice(&[gray, gray, gray]);
        }
    }
    let color = match state {
        TrayState::Ok => return rgba,
        TrayState::Syncing => [42, 120, 214],
        TrayState::Error => [226, 98, 0],
        TrayState::Paused => [98, 98, 107],
    };

    let size = width.min(height) as f32;
    let radius = size * 0.24;
    let ring = radius + size * 0.06;
    let (cx, cy) = (width as f32 - ring, height as f32 - ring);
    for y in 0..height {
        for x in 0..width {
            let distance = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let i = ((y * width + x) * 4) as usize;
            if distance <= radius {
                rgba[i..i + 3].copy_from_slice(&color);
                rgba[i + 3] = 255;
            } else if distance <= ring {
                rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    rgba
}
