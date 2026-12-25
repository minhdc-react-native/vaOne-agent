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

impl TrayState {
    /// Màu chấm trạng thái.
    fn color(self) -> [u8; 3] {
        match self {
            Self::Ok => [22, 163, 74],
            Self::Syncing => [42, 120, 214],
            Self::Error => [226, 98, 0],
            Self::Paused => [98, 98, 107],
        }
    }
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
        let _ = set_icon(app, dot.then(|| TrayState::Syncing.color()));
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
    set_icon(app, Some(state.color()))?;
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

/// `dot`: màu chấm trạng thái; None: chỉ có icon gốc.
fn set_icon(app: &AppHandle, dot: Option<[u8; 3]>) -> tauri::Result<()> {
    let (Some(tray), Some(icon)) = (app.tray_by_id(TRAY_ID), app.default_window_icon()) else {
        return Ok(());
    };
    let (width, height) = (icon.width(), icon.height());
    let rgba = draw(icon.rgba(), width, height, dot);
    tray.set_icon(Some(Image::new_owned(rgba, width, height)))
}

/// Vẽ chấm trạng thái nhỏ sát góc dưới phải, phần còn lại của icon giữ nguyên.
fn draw(source: &[u8], width: u32, height: u32, dot: Option<[u8; 3]>) -> Vec<u8> {
    let mut rgba = source.to_vec();
    let Some(color) = dot else { return rgba };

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
        let icon = draw(&[0; 32 * 32 * 4], SIZE, SIZE, Some(TrayState::Syncing.color()));
        let painted = |x: u32, y: u32| icon[((y * SIZE + x) * 4 + 3) as usize] > 0;
        assert!(painted(26, 26) && painted(31, 26) && painted(26, 31));
        // Chừa lại logo: ngoài góc phần tư dưới phải không vẽ gì.
        assert!((0..SIZE).all(|y| (0..SIZE).all(|x| (x > 18 && y > 18) || !painted(x, y))));
    }

    #[test]
    fn paused_icon_keeps_the_logo_colors() {
        const SIZE: u32 = 32;
        let logo = [226, 28, 42, 255].repeat((SIZE * SIZE) as usize);
        let icon = draw(&logo, SIZE, SIZE, Some(TrayState::Paused.color()));
        let pixel = |x: u32, y: u32| &icon[((y * SIZE + x) * 4) as usize..][..4];
        assert_eq!(pixel(5, 5), [226, 28, 42, 255]);
        assert_eq!(pixel(26, 26), [98, 98, 107, 255]);
        assert_eq!(draw(&logo, SIZE, SIZE, None), logo);
    }
}
