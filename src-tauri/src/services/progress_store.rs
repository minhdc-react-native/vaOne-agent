use std::collections::HashMap;
use std::sync::Mutex;

use vaone_tax_sync::models::{TaskProgress, TaskStatus};

#[derive(Default)]
pub struct ProgressStore {
    pub tasks: Mutex<HashMap<String, TaskProgress>>,
}

impl ProgressStore {
    /// Trả về `true` khi chuyển giữa "có tác vụ" và "không có tác vụ".
    pub fn update(&self, progress: TaskProgress) -> bool {
        let key = format!("{}:{}", progress.tax_code, progress.task.label());

        let mut tasks = self.tasks.lock().unwrap();
        let was_empty = tasks.is_empty();

        if matches!(progress.status, TaskStatus::Running) {
            tasks.insert(key, progress);
        } else {
            // Tác vụ đã kết thúc thì không còn là tác vụ đang chạy.
            tasks.remove(&key);
        }
        was_empty != tasks.is_empty()
    }

    pub fn clear(&self) {
        self.tasks.lock().unwrap().clear();
    }

    /// Tác vụ đang chạy của một mã số thuế, thứ tự cố định để giao diện không nhảy dòng.
    pub fn running_of(&self, tax_code: &str) -> Vec<TaskProgress> {
        let mut tasks = self.get_running();
        tasks.retain(|t| t.tax_code == tax_code);
        tasks.sort_by_key(|t| t.task.label());
        tasks
    }

    pub fn get_running(&self) -> Vec<TaskProgress> {
        self.tasks.lock().unwrap().values().cloned().collect()
    }
}
