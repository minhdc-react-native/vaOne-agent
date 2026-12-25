
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { showNotification } from "../lib/notification";
import { useTauriEvent } from "./useTauriEvent";

export function usePauseTaxSyncWorker() {
    const [isRunning, setIsRunning] = useState(false);
    const [loading, setLoading] = useState(true);
    // Dịch vụ có thể được bật/tắt từ cửa sổ khác (popup).
    useTauriEvent<boolean>("worker-status", setIsRunning);
    const checkWorkerStatus = async () => {
        const running = await invoke<boolean>(
            "is_tax_sync_worker_running",
        );
        setIsRunning(running);
        setLoading(false);
    };

    useEffect(() => {
        checkWorkerStatus();
    }, [])

    const stopSyncWorker = useCallback(async () => {
        try {
            await invoke("stop_tax_sync_worker");
            await invoke("app_logout_all");
        } catch (error) {
            showNotification({
                type: "warning",
                message: `Không thể dừng tax sync worker hoặc đăng xuất: ${error}`
            });
        }
    }, []);

    const startSyncWorker = useCallback(async () => {
        try {
            await invoke("start_tax_sync_worker");
        } catch (error) {
            showNotification({
                type: "warning",
                message: `Không thể chạy dịch vụ đồng bộ: ${error}`
            });
        }
    }, [])

    const setWorkerRunning = useCallback(async (running: boolean) => {
        setLoading(true);
        try {
            if (running) {
                await startSyncWorker();
            } else {
                await stopSyncWorker();
            }
            // Dịch vụ có thể từ chối chạy khi chưa có tài khoản kích hoạt.
            setIsRunning(await invoke<boolean>("is_tax_sync_worker_running"));
        } catch (error) {

        } finally {
            setLoading(false);
        }
    }, []);


    return {
        loading,
        isRunning,
        setWorkerRunning,
        stopSyncWorker,
        startSyncWorker
    }
}
