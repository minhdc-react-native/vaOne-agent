//! Cấu hình tốc độ đồng bộ, người dùng chỉnh được trong trang "Cài đặt".

use std::{collections::BTreeMap, time::Duration};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio::time::{sleep_until, Instant};

use crate::database::{db_error, Database};
use crate::error::{Result, TaxSyncError};

const SETTINGS_KEY: &str = "sync_settings";
/// Trang web cài riêng theo đường dẫn API: `{ "http://api": "http://web" }`.
const WEB_ORIGINS_KEY: &str = "web_origins";

fn api_key(url_api: &str) -> &str {
    url_api.trim().trim_end_matches('/')
}

/// Số hóa đơn tối thiểu đọc từ SQLite cho mỗi lượt đẩy của một tài khoản.
const UPLOAD_FETCH_SIZE: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncSettings {
    /// Khoảng cách tối thiểu giữa hai request tra cứu/tải hóa đơn tới cơ quan thuế.
    pub tax_delay_ms: u64,
    /// Khoảng nghỉ giữa hai lượt quét hóa đơn mới.
    pub tax_poll_secs: u64,
    /// Thời gian chờ trước khi tải tiếp các hóa đơn còn thiếu chi tiết.
    pub tax_retry_secs: u64,
    /// Thời gian tạm dừng một MST khi cơ quan thuế trả HTTP 429.
    pub tax_cooldown_secs: u64,
    /// MST bị 429 thì tự tăng khoảng cách request của riêng MST đó, bị chặn
    /// lại thì nghỉ lâu dần thêm 5 phút mỗi lần; ổn định thì giảm dần.
    pub tax_auto_slowdown: bool,
    /// Khoảng nghỉ sau mỗi lần đẩy hóa đơn sang ứng dụng.
    pub upload_delay_ms: u64,
    /// Số hóa đơn tối đa trong một lần đẩy sang ứng dụng.
    pub upload_batch_size: u32,
    /// Thời gian chờ trước khi đẩy tiếp các hóa đơn chưa đẩy được.
    pub upload_retry_secs: u64,
    /// Số lượt đồng bộ gần nhất giữ trong lịch sử của mỗi nhà cung cấp hóa đơn.
    pub supplier_history_limit: u32,
    /// Mở ứng dụng thì tự đăng nhập lại nhà cung cấp hóa đơn đang dùng.
    pub keep_supplier_session: bool,
}

impl Default for SyncSettings {
    fn default() -> Self {
        Self {
            tax_delay_ms: 10_000,
            tax_poll_secs: 60,
            tax_retry_secs: 5,
            tax_cooldown_secs: 180,
            tax_auto_slowdown: true,
            upload_delay_ms: 2_000,
            upload_batch_size: 20,
            upload_retry_secs: 5,
            supplier_history_limit: 10,
            keep_supplier_session: false,
        }
    }
}

impl SyncSettings {
    pub const MIN: Self = Self {
        tax_delay_ms: 500,
        tax_poll_secs: 60,
        tax_retry_secs: 5,
        tax_cooldown_secs: 60,
        tax_auto_slowdown: true,
        upload_delay_ms: 0,
        upload_batch_size: 1,
        upload_retry_secs: 5,
        supplier_history_limit: 1,
        keep_supplier_session: false,
    };

    pub const MAX: Self = Self {
        tax_delay_ms: 60_000,
        tax_poll_secs: 86_400,
        tax_retry_secs: 3_600,
        tax_cooldown_secs: 3_600,
        tax_auto_slowdown: true,
        upload_delay_ms: 60_000,
        upload_batch_size: 100,
        upload_retry_secs: 3_600,
        supplier_history_limit: 100,
        keep_supplier_session: false,
    };

    /// Đưa mọi giá trị về trong khoảng MIN..=MAX.
    pub fn clamped(&self) -> Self {
        let (min, max) = (Self::MIN, Self::MAX);
        Self {
            tax_delay_ms: self.tax_delay_ms.clamp(min.tax_delay_ms, max.tax_delay_ms),
            tax_poll_secs: self.tax_poll_secs.clamp(min.tax_poll_secs, max.tax_poll_secs),
            tax_retry_secs: self
                .tax_retry_secs
                .clamp(min.tax_retry_secs, max.tax_retry_secs),
            tax_cooldown_secs: self
                .tax_cooldown_secs
                .clamp(min.tax_cooldown_secs, max.tax_cooldown_secs),
            tax_auto_slowdown: self.tax_auto_slowdown,
            upload_delay_ms: self
                .upload_delay_ms
                .clamp(min.upload_delay_ms, max.upload_delay_ms),
            upload_batch_size: self
                .upload_batch_size
                .clamp(min.upload_batch_size, max.upload_batch_size),
            upload_retry_secs: self
                .upload_retry_secs
                .clamp(min.upload_retry_secs, max.upload_retry_secs),
            supplier_history_limit: self
                .supplier_history_limit
                .clamp(min.supplier_history_limit, max.supplier_history_limit),
            keep_supplier_session: self.keep_supplier_session,
        }
    }

    pub fn validate(&self) -> Result<()> {
        if *self == self.clamped() {
            Ok(())
        } else {
            Err(TaxSyncError::InvalidConfig(
                "Cấu hình đồng bộ có giá trị nằm ngoài khoảng cho phép".to_string(),
            ))
        }
    }

    /// Số hóa đơn đọc cho một lượt đẩy: bội số của upload_batch_size để
    /// không sinh ra lô lẻ khi vẫn còn hóa đơn đang chờ.
    pub fn upload_fetch_size(&self) -> u32 {
        let batch = self.upload_batch_size.max(1);
        batch * UPLOAD_FETCH_SIZE.div_ceil(batch)
    }
}

impl Database {
    fn load_setting(&self, key: &str) -> Result<Option<String>> {
        self.connect()?
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)
    }

    fn save_setting(&self, key: &str, value: &str) -> Result<()> {
        self.connect()?
            .execute(
                "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(db_error)?;
        Ok(())
    }

    fn web_origins(&self) -> Result<BTreeMap<String, String>> {
        match self.load_setting(WEB_ORIGINS_KEY)? {
            Some(raw) => {
                serde_json::from_str(&raw).map_err(|e| TaxSyncError::InvalidConfig(e.to_string()))
            }
            None => Ok(BTreeMap::new()),
        }
    }

    /// Ghi origin trang web của một đường dẫn API, thay origin cũ nếu có.
    pub fn save_web_origin(&self, url_api: &str, origin: &str) -> Result<()> {
        let mut origins = self.web_origins()?;
        origins.insert(api_key(url_api).to_string(), origin.to_string());
        let raw = serde_json::to_string(&origins)
            .map_err(|e| TaxSyncError::InvalidConfig(e.to_string()))?;
        self.save_setting(WEB_ORIGINS_KEY, &raw)
    }

    /// Origin mọi trang web cài riêng đã khai báo, kể cả khi không có tài khoản.
    pub fn declared_web_origins(&self) -> Result<Vec<String>> {
        Ok(self.web_origins()?.into_values().collect())
    }

    /// Origin các trang web cài riêng mà vẫn còn tài khoản khai báo đường dẫn API.
    pub fn active_web_origins(&self) -> Result<Vec<String>> {
        let origins = self.web_origins()?;
        if origins.is_empty() {
            return Ok(Vec::new());
        }
        let accounts = self.get_tax_accounts()?;
        Ok(origins
            .into_iter()
            .filter(|(api, _)| {
                accounts
                    .iter()
                    .any(|a| a.url_api.as_deref().is_some_and(|url| api_key(url) == api))
            })
            .map(|(_, origin)| origin)
            .collect())
    }

    /// Đọc cấu hình đồng bộ; chưa lưu lần nào thì trả giá trị mặc định.
    pub fn load_sync_settings(&self) -> Result<SyncSettings> {
        match self.load_setting(SETTINGS_KEY)? {
            Some(raw) => serde_json::from_str::<SyncSettings>(&raw)
                .map(|settings| settings.clamped())
                .map_err(|e| TaxSyncError::InvalidConfig(e.to_string())),
            None => Ok(SyncSettings::default()),
        }
    }

    pub fn save_sync_settings(&self, settings: &SyncSettings) -> Result<()> {
        settings.validate()?;
        let raw = serde_json::to_string(settings)
            .map_err(|e| TaxSyncError::InvalidConfig(e.to_string()))?;
        self.save_setting(SETTINGS_KEY, &raw)
    }
}

/// Chờ theo một giá trị trong cấu hình. Cấu hình đổi giữa chừng thì tính lại
/// hạn chờ, nên giá trị mới có hiệu lực ngay cả khi đang nghỉ dở.
pub async fn wait_setting(
    settings: &watch::Sender<SyncSettings>,
    duration: impl Fn(&SyncSettings) -> Duration,
) {
    let start = Instant::now();
    let mut receiver = settings.subscribe();

    loop {
        let deadline = start + duration(&receiver.borrow_and_update());

        tokio::select! {
            _ = sleep_until(deadline) => return,
            // Sender đang được mượn nên kênh không thể đóng trong lúc chờ.
            _ = receiver.changed() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_bounds_enforced() {
        assert!(SyncSettings::default().validate().is_ok());

        let too_fast = SyncSettings {
            tax_delay_ms: 0,
            ..Default::default()
        };
        assert!(too_fast.validate().is_err());
        assert_eq!(too_fast.clamped().tax_delay_ms, 500);
    }

    #[test]
    fn fetch_size_is_multiple_of_batch() {
        for (batch, expected) in [(1, 100), (20, 100), (30, 120), (100, 100)] {
            let settings = SyncSettings {
                upload_batch_size: batch,
                ..Default::default()
            };
            assert_eq!(settings.upload_fetch_size(), expected);
        }
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = std::env::temp_dir().join(format!("vaone-settings-{}", uuid::Uuid::new_v4()));
        let db = Database::new(dir.join("test.sqlite3")).unwrap();
        assert_eq!(db.load_sync_settings().unwrap(), SyncSettings::default());

        let mut settings = SyncSettings {
            tax_delay_ms: 3_500,
            upload_batch_size: 50,
            keep_supplier_session: true,
            ..Default::default()
        };
        db.save_sync_settings(&settings).unwrap();
        settings.upload_batch_size = 10;
        db.save_sync_settings(&settings).unwrap();
        assert_eq!(db.load_sync_settings().unwrap(), settings);

        settings.upload_batch_size = 0;
        assert!(db.save_sync_settings(&settings).is_err());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn web_origin_follows_accounts() {
        let dir = std::env::temp_dir().join(format!("vaone-origins-{}", uuid::Uuid::new_v4()));
        let db = Database::new(dir.join("test.sqlite3")).unwrap();
        let run = |sql: &str| db.connect().unwrap().execute(sql, []).unwrap();

        db.save_web_origin("http://api:1/", "http://web:1").unwrap();
        assert!(db.active_web_origins().unwrap().is_empty());
        assert_eq!(db.declared_web_origins().unwrap(), ["http://web:1"]);

        run("INSERT INTO tax_accounts (tax_code, username, password_key, start_date, url_api)
             VALUES ('1', 'u', 'k', '2026-12-01', ' http://api:1 ')");
        assert_eq!(db.active_web_origins().unwrap(), ["http://web:1"]);

        // Đổi địa chỉ web thì địa chỉ cũ hết hiệu lực.
        db.save_web_origin("http://api:1", "http://web:2").unwrap();
        assert_eq!(db.active_web_origins().unwrap(), ["http://web:2"]);
        assert_eq!(db.declared_web_origins().unwrap(), ["http://web:2"]);

        run("UPDATE tax_accounts SET url_api = NULL");
        assert!(db.active_web_origins().unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn wait_applies_changed_setting_immediately() {
        let (sender, _) = watch::channel(SyncSettings {
            tax_poll_secs: 3_600,
            ..Default::default()
        });
        let start = Instant::now();

        tokio::join!(
            wait_setting(&sender, |s| Duration::from_secs(s.tax_poll_secs)),
            async {
                tokio::time::sleep(Duration::from_secs(10)).await;
                sender.send_modify(|s| s.tax_poll_secs = 60);
            }
        );

        assert_eq!(start.elapsed().as_secs(), 60);
    }
}
