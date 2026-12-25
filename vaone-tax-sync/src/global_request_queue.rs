use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::StatusCode;
use tokio::sync::{watch, Mutex, MutexGuard};
use tokio::time::{sleep, sleep_until, Instant};
use tokio_util::sync::CancellationToken;

use crate::error::TaxSyncError;
use crate::settings::SyncSettings;

/// Số lần nhân đôi khoảng cách tối đa (2^3 = chậm gấp 8 lần).
const MAX_SLOWDOWN_LEVEL: u32 = 3;

/// Số request thành công (không bị chặn thêm) cần có để giảm một mức.
const SUCCESSES_TO_RECOVER: u32 = 50;

/// Gọi lại mà vẫn bị chặn thì mỗi lần nghỉ thêm chừng này: 5, 10, 15... phút.
const COOLDOWN_STEP_SECS: u64 = 300;

/// Mức giảm tốc của một MST: tăng khi bị 429, giảm dần khi chạy ổn định.
struct Slowdown {
    level: u32,
    /// Số lần bị chặn liên tiếp, về 0 khi gọi hóa đơn thành công.
    blocks: u32,
    successes: u32,
    last_request: Instant,
}

impl Slowdown {
    fn delay_ms(&self, base_ms: u64) -> u64 {
        (base_ms << self.level).min(SyncSettings::MAX.tax_delay_ms)
    }
}

/// MST đang bị gọi chậm lại, dùng để hiển thị.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SlowedTaxCode {
    pub tax_code: String,
    pub delay_ms: u64,
}

/// Đếm số request đang chờ, tự giảm khi thôi chờ vì bất kỳ lý do gì.
struct WaitingGuard<'a>(&'a AtomicUsize);

impl<'a> WaitingGuard<'a> {
    fn new(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self(counter)
    }
}

impl Drop for WaitingGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub struct GlobalRequestQueue {
    // Khóa chung: đảm bảo các request không chạy đồng thời.
    lock: Mutex<()>,

    // Cấu hình hiện hành: khoảng cách giữa hai request, thời gian cooldown.
    settings: watch::Receiver<SyncSettings>,

    // Chỉ chứa các MST đang bị giảm tốc; MST khác theo khoảng cách chung.
    slowdowns: std::sync::Mutex<HashMap<String, Slowdown>>,

    // Thời điểm request gần nhất.
    last_request: Mutex<Option<Instant>>,

    // Cooldown riêng cho từng mã số thuế.
    tax_cool_downs: Mutex<HashMap<String, Instant>>,

    // Tổng số request đang chờ.
    waiting_requests: AtomicUsize,
}

impl GlobalRequestQueue {
    pub fn new(settings: watch::Receiver<SyncSettings>) -> Arc<Self> {
        Arc::new(Self {
            lock: Mutex::new(()),
            settings,
            slowdowns: Default::default(),
            last_request: Mutex::new(None),
            tax_cool_downs: Mutex::new(HashMap::new()),
            waiting_requests: AtomicUsize::new(0),
        })
    }

    /// Lấy thời gian cooldown còn lại của một MST.
    pub async fn tax_code_cooldown_remaining(&self, tax_code: &str) -> Option<Duration> {
        let mut cooldowns = self.tax_cool_downs.lock().await;

        match cooldowns.get(tax_code).copied() {
            Some(until) => {
                let now = Instant::now();

                if now < until {
                    Some(until - now)
                } else {
                    cooldowns.remove(tax_code);
                    None
                }
            }
            None => None,
        }
    }

    /// MST đang cooldown thì báo lỗi ngay thay vì chờ, để nơi gọi
    /// chuyển sang MST khác.
    async fn ensure_not_in_cooldown(&self, tax_code: &str) -> Result<(), TaxSyncError> {
        match self.tax_code_cooldown_remaining(tax_code).await {
            Some(remaining) => Err(TaxSyncError::RateLimited {
                tax_code: tax_code.to_string(),
                retry_after_secs: remaining.as_secs() + 1,
            }),
            None => Ok(()),
        }
    }

    /// Chờ đến lượt gửi request và trả về khóa chung.
    async fn acquire(&self, tax_code: &str) -> Result<MutexGuard<'_, ()>, TaxSyncError> {
        loop {
            self.ensure_not_in_cooldown(tax_code).await?;

            // Phần chờ thêm của MST bị giảm tốc nằm ngoài khóa chung,
            // nên không làm chậm các MST khác.
            if let Some(remaining) = self.slowdown_remaining(tax_code) {
                sleep(remaining).await;
                continue;
            }

            let guard = self.lock.lock().await;

            // Khoảng cách tối thiểu giữa hai request toàn hệ thống.
            let last = *self.last_request.lock().await;
            if let Some(last) = last {
                let delay_ms = self.settings.borrow().tax_delay_ms;
                sleep_until(last + Duration::from_millis(delay_ms)).await;
            }

            // Trạng thái của MST có thể đã đổi trong lúc chờ khóa.
            self.ensure_not_in_cooldown(tax_code).await?;
            if self.slowdown_remaining(tax_code).is_some() {
                continue;
            }

            let now = Instant::now();
            *self.last_request.lock().await = Some(now);
            if let Some(slowdown) = self.slowdowns().get_mut(tax_code) {
                slowdown.last_request = now;
            }

            return Ok(guard);
        }
    }

    /// Thực hiện request theo giới hạn toàn cục và giới hạn riêng của MST.
    ///
    /// Trả `RateLimited` nếu MST đang cooldown, `Cancelled` nếu bị dừng.
    pub async fn execute<F, Fut, T>(
        &self,
        tax_code: &str,
        cancel: &CancellationToken,
        request: F,
    ) -> anyhow::Result<T>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<T>>,
    {
        let waiting = WaitingGuard::new(&self.waiting_requests);

        // Giữ khóa toàn cục đến khi request hoàn tất.
        let _guard = tokio::select! {
            biased;
            _ = cancel.cancelled() => anyhow::bail!(TaxSyncError::Cancelled),
            guard = self.acquire(tax_code) => guard?,
        };

        drop(waiting);
        println!("[request-queue][{}] Bắt đầu request", tax_code);

        let result = tokio::select! {
            _ = cancel.cancelled() => anyhow::bail!(TaxSyncError::Cancelled),
            result = request() => result,
        };

        if result.is_ok() {
            self.on_success(tax_code);
        }

        result
    }

    /// Các mức giảm tốc hiện hành; tắt tự giảm tốc thì xóa hết.
    fn slowdowns(&self) -> std::sync::MutexGuard<'_, HashMap<String, Slowdown>> {
        let auto = self.settings.borrow().tax_auto_slowdown;
        let mut slowdowns = self.slowdowns.lock().unwrap_or_else(|e| e.into_inner());
        if !auto {
            slowdowns.clear();
        }
        slowdowns
    }

    /// Thời gian MST bị giảm tốc còn phải chờ trước request tiếp theo.
    fn slowdown_remaining(&self, tax_code: &str) -> Option<Duration> {
        let base_ms = self.settings.borrow().tax_delay_ms;
        let slowdowns = self.slowdowns();
        let slowdown = slowdowns.get(tax_code)?;
        let delay = Duration::from_millis(slowdown.delay_ms(base_ms));

        delay
            .checked_sub(slowdown.last_request.elapsed())
            .filter(|remaining| !remaining.is_zero())
    }

    fn on_success(&self, tax_code: &str) {
        let mut slowdowns = self.slowdowns();
        let Some(slowdown) = slowdowns.get_mut(tax_code) else {
            return;
        };

        slowdown.successes += 1;
        if slowdown.successes >= SUCCESSES_TO_RECOVER {
            slowdown.successes = 0;
            slowdown.level -= 1;
            if slowdown.level == 0 {
                slowdowns.remove(tax_code);
            }
        }
    }

    fn on_rate_limited(&self, tax_code: &str) {
        if !self.settings.borrow().tax_auto_slowdown {
            return;
        }

        let now = Instant::now();
        let mut slowdowns = self.slowdowns();
        let slowdown = slowdowns.entry(tax_code.to_string()).or_insert(Slowdown {
            level: 0,
            blocks: 0,
            successes: 0,
            last_request: now,
        });
        slowdown.level = (slowdown.level + 1).min(MAX_SLOWDOWN_LEVEL);
        slowdown.blocks = slowdown.blocks.saturating_add(1);
        slowdown.successes = 0;
    }

    /// Gọi hóa đơn được trở lại: lần bị chặn sau nghỉ theo cấu hình ban đầu.
    /// Không tính captcha/đăng nhập, vì các request này có thể vẫn chạy được
    /// trong khi request hóa đơn đang bị chặn.
    pub fn reset_blocks(&self, tax_code: &str) {
        if let Some(slowdown) = self.slowdowns().get_mut(tax_code) {
            slowdown.blocks = 0;
        }
    }

    pub fn is_slowed(&self, tax_code: &str) -> bool {
        self.slowdowns().contains_key(tax_code)
    }

    /// Các MST đang bị gọi chậm lại và khoảng cách đang áp dụng.
    pub fn slowed_tax_codes(&self) -> Vec<SlowedTaxCode> {
        let base_ms = self.settings.borrow().tax_delay_ms;
        let mut slowed: Vec<_> = self
            .slowdowns()
            .iter()
            .map(|(tax_code, slowdown)| SlowedTaxCode {
                tax_code: tax_code.clone(),
                delay_ms: slowdown.delay_ms(base_ms),
            })
            .collect();
        slowed.sort_by(|a, b| a.tax_code.cmp(&b.tax_code));
        slowed
    }

    /// Số giây cooldown khi bị 429: theo cấu hình, nhưng không ngắn hơn
    /// thời gian cơ quan thuế yêu cầu qua header Retry-After. Bị chặn liên
    /// tiếp thì tăng dần theo COOLDOWN_STEP_SECS, tối đa bằng giới hạn cấu hình.
    fn cooldown_secs(&self, tax_code: &str, retry_after: Option<u64>) -> u64 {
        let configured = self.settings.borrow().tax_cooldown_secs;
        let blocks = self.slowdowns().get(tax_code).map_or(0, |s| s.blocks);
        let pause = if blocks == 0 {
            configured
        } else {
            ((configured / COOLDOWN_STEP_SECS + u64::from(blocks)) * COOLDOWN_STEP_SECS)
                .min(SyncSettings::MAX.tax_cooldown_secs)
        };
        pause.max(retry_after.unwrap_or(0))
    }

    /// Nếu response là 429 thì đặt cooldown cho MST và trả lỗi RateLimited.
    pub async fn check_rate_limit(
        &self,
        tax_code: &str,
        status: StatusCode,
        headers: &HeaderMap,
    ) -> Result<(), TaxSyncError> {
        if status != StatusCode::TOO_MANY_REQUESTS {
            return Ok(());
        }

        let retry_after = headers
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok());
        let retry_after_secs = self.cooldown_secs(tax_code, retry_after);

        self.set_tax_code_cooldown(tax_code, Duration::from_secs(retry_after_secs))
            .await;

        Err(TaxSyncError::RateLimited {
            tax_code: tax_code.to_string(),
            retry_after_secs,
        })
    }

    /// Đặt cooldown riêng cho một mã số thuế.
    pub async fn set_tax_code_cooldown(&self, tax_code: &str, duration: Duration) {
        let new_until = Instant::now() + duration;

        let mut cooldowns = self.tax_cool_downs.lock().await;

        let until = cooldowns.entry(tax_code.to_string()).or_insert(new_until);

        // Nếu đã có cooldown dài hơn thì giữ thời gian dài hơn.
        if new_until > *until {
            *until = new_until;
        }

        self.on_rate_limited(tax_code);

        println!(
            "[request-queue][{}] Bị giới hạn 429, cooldown {} giây",
            tax_code,
            duration.as_secs()
        );
    }

    /// Số request hiện đang chờ.
    pub fn waiting_count(&self) -> usize {
        self.waiting_requests.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (watch::Sender<SyncSettings>, Arc<GlobalRequestQueue>) {
        let (settings, receiver) = watch::channel(SyncSettings {
            tax_delay_ms: 2_000,
            ..Default::default()
        });
        (settings, GlobalRequestQueue::new(receiver))
    }

    async fn send(queue: &GlobalRequestQueue, tax_code: &str) -> anyhow::Result<()> {
        queue
            .execute(tax_code, &CancellationToken::new(), || async { Ok(()) })
            .await
    }

    fn delay_of(queue: &GlobalRequestQueue, tax_code: &str) -> Option<u64> {
        queue
            .slowed_tax_codes()
            .into_iter()
            .find(|s| s.tax_code == tax_code)
            .map(|s| s.delay_ms)
    }

    const COOLDOWN: Duration = Duration::from_secs(180);

    #[tokio::test(start_paused = true)]
    async fn only_blocked_tax_code_slows_down() {
        let (_settings, queue) = setup();
        for expected in [4_000, 8_000, 16_000, 16_000] {
            queue.set_tax_code_cooldown("A", COOLDOWN).await;
            assert_eq!(delay_of(&queue, "A"), Some(expected));
        }
        assert!(!queue.is_slowed("B"));

        // A đang cooldown: báo lỗi ngay, không chờ.
        let start = Instant::now();
        let error = send(&queue, "A").await.unwrap_err();
        assert!(error
            .downcast_ref::<TaxSyncError>()
            .unwrap()
            .is_rate_limited());
        assert_eq!(start.elapsed(), Duration::ZERO);

        sleep(COOLDOWN + Duration::from_secs(1)).await;
        send(&queue, "A").await.unwrap();

        // A phải chờ 16 giây; B vẫn chạy cách nhau 2 giây trong lúc đó.
        let start = Instant::now();
        let ((), ()) = tokio::join!(
            async {
                send(&queue, "A").await.unwrap();
                assert!(start.elapsed().as_secs() >= 16);
            },
            async {
                for i in 1..=5 {
                    send(&queue, "B").await.unwrap();
                    assert_eq!(start.elapsed().as_secs(), i * 2);
                }
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn recovers_after_stable_requests_of_same_tax_code() {
        let (settings, queue) = setup();
        queue.set_tax_code_cooldown("A", Duration::ZERO).await;
        queue.set_tax_code_cooldown("A", Duration::ZERO).await;
        assert_eq!(delay_of(&queue, "A"), Some(8_000));

        // Request của MST khác và request lỗi không được tính.
        for _ in 0..60 {
            send(&queue, "B").await.unwrap();
        }
        let failed: anyhow::Result<()> = queue
            .execute("A", &CancellationToken::new(), || async {
                anyhow::bail!("HTTP 500")
            })
            .await;
        assert!(failed.is_err());
        for _ in 0..49 {
            send(&queue, "A").await.unwrap();
        }
        assert_eq!(delay_of(&queue, "A"), Some(8_000));
        send(&queue, "A").await.unwrap();
        assert_eq!(delay_of(&queue, "A"), Some(4_000));
        for _ in 0..50 {
            send(&queue, "A").await.unwrap();
        }
        assert!(!queue.is_slowed("A"));

        // Tắt thì bỏ giảm tốc, bật lại không khôi phục mức cũ.
        queue.set_tax_code_cooldown("A", Duration::ZERO).await;
        settings.send_modify(|s| s.tax_auto_slowdown = false);
        assert!(!queue.is_slowed("A"));
        queue.set_tax_code_cooldown("A", Duration::ZERO).await;
        settings.send_modify(|s| s.tax_auto_slowdown = true);
        assert!(!queue.is_slowed("A"));

        settings.send_modify(|s| s.tax_delay_ms = 50_000);
        queue.set_tax_code_cooldown("A", Duration::ZERO).await;
        assert_eq!(delay_of(&queue, "A"), Some(60_000));
    }

    #[tokio::test(start_paused = true)]
    async fn rate_limited_response_sets_cooldown_and_slows_down() {
        let (_settings, queue) = setup();
        let mut headers = HeaderMap::new();

        assert!(queue
            .check_rate_limit("A", StatusCode::UNAUTHORIZED, &headers)
            .await
            .is_ok());
        assert!(queue.tax_code_cooldown_remaining("A").await.is_none());

        headers.insert(RETRY_AFTER, "300".parse().unwrap());
        let error = queue
            .check_rate_limit("A", StatusCode::TOO_MANY_REQUESTS, &headers)
            .await
            .unwrap_err();
        assert!(error.is_rate_limited());
        let remaining = queue.tax_code_cooldown_remaining("A").await.unwrap();
        assert_eq!(remaining.as_secs(), 300);
        assert_eq!(delay_of(&queue, "A"), Some(4_000));
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_block_pauses_longer() {
        let (settings, queue) = setup();
        let headers = HeaderMap::new();
        let block = || async {
            queue
                .check_rate_limit("A", StatusCode::TOO_MANY_REQUESTS, &headers)
                .await
                .unwrap_err();
            let paused = queue.tax_code_cooldown_remaining("A").await.unwrap();
            sleep(paused).await;
            paused.as_secs()
        };

        for expected in [180, 300, 600, 900] {
            assert_eq!(block().await, expected);
        }

        // Captcha/đăng nhập thành công chưa tính là gọi lại được.
        send(&queue, "A").await.unwrap();
        assert_eq!(block().await, 1_200);

        queue.reset_blocks("A");
        assert_eq!(block().await, 180);
        assert_eq!(block().await, 300);

        // Tăng tiếp từ mức cấu hình, không vượt quá 60 phút.
        queue.reset_blocks("A");
        settings.send_modify(|s| s.tax_cooldown_secs = 600);
        for expected in [600, 900, 1_200] {
            assert_eq!(block().await, expected);
        }
        for _ in 0..10 {
            block().await;
        }
        assert_eq!(block().await, 3_600);

        // Tắt tự giảm tốc: luôn nghỉ đúng theo cấu hình.
        settings.send_modify(|s| {
            s.tax_cooldown_secs = 180;
            s.tax_auto_slowdown = false;
        });
        assert_eq!(block().await, 180);
        assert_eq!(block().await, 180);
    }

    #[tokio::test(start_paused = true)]
    async fn cancelled_wait_keeps_error_type() {
        let (_settings, queue) = setup();
        let cancel = CancellationToken::new();
        send(&queue, "A").await.unwrap();

        let (result, _) = tokio::join!(queue.execute("A", &cancel, || async { Ok(()) }), async {
            sleep(Duration::from_secs(1)).await;
            cancel.cancel();
        });

        assert!(matches!(
            result.unwrap_err().downcast_ref::<TaxSyncError>(),
            Some(TaxSyncError::Cancelled)
        ));
        assert_eq!(queue.waiting_count(), 0);
    }
}
