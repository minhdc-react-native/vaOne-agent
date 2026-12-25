//! Chống in trùng: web gửi lại cùng mã lệnh in (mất kết nối giữa chừng, bấm lại)
//! thì nhận kết quả của lần in trước, không in thêm.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};

use tokio::sync::Mutex as AsyncMutex;

/// Chỉ cần nhớ các lệnh gần đây.
const MAX_JOBS: usize = 500;

/// Kết quả lần in thành công (`printed`); None: chưa in được.
type Slot = Arc<AsyncMutex<Option<bool>>>;

#[derive(Default)]
pub struct PrintJobs(Mutex<VecDeque<(String, Slot)>>);

impl PrintJobs {
    fn slot(&self, id: &str) -> Slot {
        let mut jobs = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, slot)) = jobs.iter().find(|(job, _)| job == id) {
            return slot.clone();
        }
        if jobs.len() >= MAX_JOBS {
            jobs.pop_front();
        }
        let slot = Slot::default();
        jobs.push_back((id.to_string(), slot.clone()));
        slot
    }

    /// Lệnh trùng mã đang in dở thì chờ. Lệnh trước bị lỗi thì in lại bình thường.
    pub async fn run_once(
        &self,
        id: &str,
        print: impl Future<Output = Result<bool, String>>,
    ) -> Result<bool, String> {
        let slot = self.slot(id);
        let mut done = slot.lock().await;
        if let Some(printed) = *done {
            return Ok(printed);
        }
        let printed = print.await?;
        *done = Some(printed);
        Ok(printed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test]
    async fn same_job_prints_once_but_failed_job_can_retry() {
        let jobs = PrintJobs::default();
        let count = AtomicU32::new(0);
        let print = |result: Result<bool, String>| {
            let count = &count;
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                tokio::task::yield_now().await;
                result
            }
        };

        assert!(jobs.run_once("a", print(Err("hết giấy".into()))).await.is_err());
        // Hai yêu cầu cùng lúc: chỉ một lần in.
        let (x, y) = tokio::join!(
            jobs.run_once("a", print(Ok(false))),
            jobs.run_once("a", print(Ok(true)))
        );
        assert_eq!((x, y), (Ok(false), Ok(false)));
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert_eq!(jobs.run_once("b", print(Ok(true))).await, Ok(true));
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn forgets_oldest_jobs() {
        let jobs = PrintJobs::default();
        for i in 0..MAX_JOBS + 10 {
            jobs.slot(&i.to_string());
        }
        assert_eq!(jobs.0.lock().unwrap().len(), MAX_JOBS);
    }
}
