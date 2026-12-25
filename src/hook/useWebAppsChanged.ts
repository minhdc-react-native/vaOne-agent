import { useEffect, useRef } from "react";
import { useLatest } from "./useLatest";
import { useTauriEvent } from "./useTauriEvent";

const REFRESH_DELAY = 1000;

/**
 * Gọi khi web app kết nối/ngắt, tài khoản thuế hoặc số liệu hóa đơn thay đổi.
 * Tray báo dồn dập khi đang tải hóa đơn nên được gộp lại, tránh đọc database liên tục.
 */
export function useWebAppsChanged(onChanged: () => void) {
    const latest = useLatest(onChanged);
    const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
    useTauriEvent("web-apps-changed", () => {
        if (timer.current) return;
        timer.current = setTimeout(() => {
            timer.current = undefined;
            latest.current();
        }, REFRESH_DELAY);
    });
    useEffect(() => () => {
        clearTimeout(timer.current);
        timer.current = undefined;
    }, []);
}
