//! Icon khay đổi theo trạng thái dịch vụ đồng bộ.

use std::sync::Mutex;
use std::time::Duration;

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

/// Chấm trạng thái hiện rồi ẩn, mỗi nhịp dài chừng này khi đang đồng bộ.
const BLINK_INTERVAL: Duration = Duration::from_millis(600);

struct Shown {
    state: Option<TrayState>,
    /// Đang có thread nhấp nháy; chỉ được có một.
    blinking: bool,
}

static LAST: Mutex<Shown> = Mutex::new(Shown {
    state: None,
    blinking: false,
});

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
        if last.state == Some(state) {
            return;
        }
        if apply(&app, state).is_ok() {
            last.state = Some(state);
            if state == TrayState::Syncing && !last.blinking {
                last.blinking = true;
                let app = app.clone();
                std::thread::spawn(move || blink(&app));
            }
        }
    });
}

/// Nhấp nháy tới khi hết đồng bộ. Trạng thái mới do `refresh` vẽ nên thoát là đủ.
fn blink(app: &AppHandle) {
    let mut dot = true;
    loop {
        std::thread::sleep(BLINK_INTERVAL);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.state != Some(TrayState::Syncing) {
            last.blinking = false;
            return;
        }
        dot = !dot;
        // Nhịp ẩn chấm chính là icon gốc.
        let frame = if dot { TrayState::Syncing } else { TrayState::Ok };
        let _ = set_icon(app, frame);
    }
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
    set_icon(app, state)?;
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return Ok(());
    };
    let label = match state {
        TrayState::Ok => "Đang hoạt động",
        TrayState::Syncing => "Đang đồng bộ",
        TrayState::Error => "Có tài khoản lỗi đăng nhập",
        TrayState::Paused => "Đã tạm dừng",
    };
    tray.set_tooltip(Some(format!("vaOne plugin - {label}")))
}

fn set_icon(app: &AppHandle, state: TrayState) -> tauri::Result<()> {
    let (Some(tray), Some(icon)) = (app.tray_by_id(TRAY_ID), app.default_window_icon()) else {
        return Ok(());
    };
    let (width, height) = (icon.width(), icon.height());
    let rgba = draw(icon.rgba(), width, height, state);
    tray.set_icon(Some(Image::new_owned(rgba, width, height)))
}

/// Vẽ chấm trạng thái nhỏ sát góc dưới phải; tạm dừng thì chuyển icon sang xám.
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
    let radius = size * 0.15;
    let ring = radius + size * 0.04;
    let (cx, cy) = (width as f32 - ring, height as f32 - ring);
    for y in 0..height {
        for x in 0..width {
            let distance = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let i = ((y * width + x) * 4) as usize;
            // Khử răng cưa: chấm nhỏ nên mép cứng sẽ nhìn méo.
            let mut paint = |color: [u8; 3], edge: f32| {
                let cover = (edge - distance + 0.5).clamp(0.0, 1.0);
                let alpha = rgba[i + 3] as f32 / 255.0;
                let out = cover + alpha * (1.0 - cover);
                if cover > 0.0 {
                    for c in 0..3 {
                        let under = rgba[i + c] as f32 * alpha * (1.0 - cover);
                        rgba[i + c] = ((color[c] as f32 * cover + under) / out).round() as u8;
                    }
                    rgba[i + 3] = (out * 255.0).round() as u8;
                }
            };
            paint([255; 3], ring);
            paint(color, radius);
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_sits_in_the_bottom_right_corner() {
        const SIZE: u32 = 32;
        let icon = draw(&[0; 32 * 32 * 4], SIZE, SIZE, TrayState::Syncing);
        let painted = |x: u32, y: u32| icon[((y * SIZE + x) * 4 + 3) as usize] > 0;
        assert!(painted(26, 26) && painted(31, 26) && painted(26, 31));
        // Chừa lại logo: ngoài góc phần tư dưới phải không vẽ gì.
        assert!((0..SIZE).all(|y| (0..SIZE).all(|x| (x > 18 && y > 18) || !painted(x, y))));
    }
}
