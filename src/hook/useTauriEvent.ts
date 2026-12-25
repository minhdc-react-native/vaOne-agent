import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { useLatest } from "./useLatest";

/** Lắng nghe event Tauri, tự hủy khi unmount (kể cả khi listen chưa xong). */
export function useTauriEvent<T>(name: string, handler: (payload: T) => void) {
    const latest = useLatest(handler);

    useEffect(() => {
        let disposed = false;
        let unlisten: (() => void) | undefined;

        listen<T>(name, (event) => latest.current(event.payload)).then((fn) => {
            if (disposed) fn();
            else unlisten = fn;
        });

        return () => {
            disposed = true;
            unlisten?.();
        };
    }, [name]);
}
