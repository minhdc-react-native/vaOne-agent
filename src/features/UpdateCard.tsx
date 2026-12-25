import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { CircleCheck, Download, RefreshCw, TriangleAlert } from "lucide-react";
import Button from "../components/Button";
import Progress from "../components/Progress";
import { useTauriEvent } from "../hook/useTauriEvent";
import type { IUpdateAvailable } from "../hook/useAppUpdate";

interface UpdateProgress {
    message?: string;
    downloaded?: number;
    total?: number;
}

type Status = "checking" | "latest" | "available" | "installing" | "error";

/** Tự kiểm tra phiên bản khi mở và cập nhật ngay tại chỗ. */
export function UpdateCard({ version }: { version: string }) {
    const [status, setStatus] = useState<Status>("checking");
    const [update, setUpdate] = useState<IUpdateAvailable | null>(null);
    const [error, setError] = useState("");
    const [progress, setProgress] = useState<UpdateProgress>({});
    // Kết quả kiểm tra về muộn không được ghi đè màn hình đang cài đặt.
    const installing = useRef(false);

    const check = useCallback(async () => {
        setStatus("checking");
        try {
            const found = await invoke<IUpdateAvailable | null>("fetch_update");
            if (installing.current) return;
            setUpdate(found);
            setStatus(found ? "available" : "latest");
        } catch (err) {
            if (installing.current) return;
            setError(`Không kiểm tra được phiên bản mới: ${err}`);
            setStatus("error");
        }
    }, []);

    useEffect(() => {
        check();
    }, [check]);

    // Rời trang rồi quay lại khi đang tải: event tiến trình đưa về đúng trạng thái.
    useTauriEvent<UpdateProgress>("update-progress", (payload) => {
        installing.current = true;
        setProgress((prev) => ({ ...prev, ...payload }));
        setStatus("installing");
    });
    useTauriEvent<string>("update-failed", (message) => {
        installing.current = false;
        setError(`Cập nhật không thành công: ${message}`);
        setStatus("error");
    });

    const install = async () => {
        installing.current = true;
        setProgress({ message: "Đang chuẩn bị..." });
        setStatus("installing");
        // Thành công thì ứng dụng tự khởi động lại; lỗi được báo qua "update-failed".
        await invoke("install_update").catch(console.error);
    };

    return (
        <section className="rounded-lg border border-border bg-white p-4">
            <div className="flex items-center justify-between gap-2">
                <h3 className="text-base font-semibold">Phiên bản {version}</h3>
                {(status === "latest" || status === "error" || status === "checking") && (
                    <Button
                        variant="ghost"
                        className="h-6 px-2"
                        disabled={status === "checking"}
                        icon={<RefreshCw size={13} className={status === "checking" ? "animate-spin" : undefined} />}
                        onClick={check}
                    >
                        Kiểm tra lại
                    </Button>
                )}
            </div>

            <div className="mt-2" aria-live="polite">
                {status === "checking" && <p className="text-muted-foreground">Đang kiểm tra phiên bản mới...</p>}
                {status === "latest" && (
                    <p className="flex items-center gap-1.5 text-success">
                        <CircleCheck size={14} /> Bạn đang dùng phiên bản mới nhất.
                    </p>
                )}
                {status === "error" && (
                    <p className="flex items-start gap-1.5 text-warning">
                        <TriangleAlert size={14} className="mt-px shrink-0" />
                        <span className="min-w-0 wrap-break-word">{error}</span>
                    </p>
                )}
                {status === "available" && update && (
                    <div className="rounded-md bg-info-soft p-3">
                        <div className="font-semibold text-info">Đã có phiên bản {update.newVersion}</div>
                        <p className="mt-1 max-h-40 overflow-y-auto whitespace-pre-line wrap-break-word">{update.notes}</p>
                        <div className="mt-2.5 flex items-center justify-between gap-2">
                            <span className="text-xs text-muted-foreground">Ứng dụng sẽ khởi động lại sau khi cài.</span>
                            <Button icon={<Download size={13} />} onClick={install}>Cập nhật ngay</Button>
                        </div>
                    </div>
                )}
                {status === "installing" && (
                    <div className="space-y-1.5">
                        <p>{progress.message ?? "Đang cập nhật..."}</p>
                        <Progress message={progress.message} value={progress.downloaded ?? 0} total={progress.total} unit="MB" />
                        <p className="text-xs text-muted-foreground">Vui lòng không tắt ứng dụng. Ứng dụng sẽ tự khởi động lại.</p>
                    </div>
                )}
            </div>
        </section>
    );
}
