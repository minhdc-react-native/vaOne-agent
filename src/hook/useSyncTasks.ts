import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { TaskProgress } from "../pages/ProgressTask";
import { useTauriEvent } from "./useTauriEvent";

const keyOf = (t: TaskProgress) => `${t.tax_code}:${t.task}`;

/** Các tác vụ đồng bộ đang chạy, cập nhật theo thời gian thực. */
export function useSyncTasks() {
    const [tasks, setTasks] = useState<TaskProgress[]>([]);

    useTauriEvent<TaskProgress>("tax-sync-progress", (progress) => {
        const key = keyOf(progress);
        setTasks((prev) => {
            if (progress.status !== "running") {
                return prev.filter((item) => keyOf(item) !== key);
            }
            return prev.some((item) => keyOf(item) === key)
                ? prev.map((item) => (keyOf(item) === key ? progress : item))
                : [...prev, progress];
        });
    });

    useTauriEvent<boolean>("worker-status", (running) => {
        if (!running) setTasks([]);
    });

    useEffect(() => {
        let mounted = true;
        invoke<TaskProgress[]>("sync_current_progress")
            .then((current) => {
                if (!mounted) return;
                // Event nhận được trong lúc chờ là dữ liệu mới hơn.
                setTasks((prev) => [
                    ...current.filter((c) => !prev.some((p) => keyOf(p) === keyOf(c))),
                    ...prev,
                ]);
            })
            .catch((error) => console.error("[sync tasks]", error));
        return () => {
            mounted = false;
        };
    }, []);

    return tasks;
}
