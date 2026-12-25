import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronRight, Settings, TriangleAlert } from "lucide-react";
import Button from "../components/Button";
import { ServiceStatus, ServiceToggle, TaskList } from "../features/ServiceStatus";
import { useOverview } from "../hook/useOverview";
import { useTauriEvent } from "../hook/useTauriEvent";
import { formatNumber } from "../lib/utils";

const open = (route: string) => invoke("open_main_route", { route }).catch(console.error);

export default function TrayPopup() {
    // Popup chỉ ẩn chứ không đóng: khi ẩn thì ngừng truy vấn số liệu.
    const [visible, setVisible] = useState(true);
    useTauriEvent<boolean>("popup-visible", setVisible);
    useEffect(() => {
        invoke("popup_ready").catch(console.error);
    }, []);

    const { query, totals, state, scanText, tasks, loading, isRunning, setWorkerRunning } = useOverview(visible);
    const names = useMemo(
        () => new Map(query.data?.accounts.map((a) => [a.tax_code, a.name])),
        [query.data],
    );
    const stat = (value: number) => (query.data ? formatNumber(value) : "–");
    const failed = totals.failedDetail + totals.failedUpload;

    return (
        <div className="flex h-screen flex-col divide-y divide-border border border-border bg-white">
            <div className="flex items-center gap-1 p-3">
                <div className="min-w-0 flex-1">
                    <ServiceStatus state={state} detail={tasks.length ? `${tasks.length} tác vụ đang chạy` : scanText} loading={loading} />
                </div>
                <button
                    type="button"
                    aria-label="Cài đặt"
                    title="Cài đặt"
                    onClick={() => open("/settings")}
                    className="grid size-7 shrink-0 cursor-pointer place-items-center rounded-md text-muted-foreground hover:bg-muted"
                >
                    <Settings size={15} />
                </button>
            </div>

            {totals.blocked > 0 && (
                <button
                    type="button"
                    onClick={() => open("/dashboard")}
                    className="flex cursor-pointer items-center gap-2 bg-warning-soft px-3 py-2 text-left font-medium text-warning hover:underline"
                >
                    <TriangleAlert size={14} />
                    <span className="flex-1">{totals.blocked} tài khoản lỗi đăng nhập</span>
                    <ChevronRight size={14} />
                </button>
            )}

            <div className="grid grid-cols-[1.3fr_1fr_1fr] gap-2 px-3 py-2.5 tabular-nums">
                {[
                    ["Hóa đơn", stat(totals.total)],
                    ["Chờ xử lý", stat(totals.pendingDetail + totals.pendingUpload)],
                    ["Lỗi", stat(failed)],
                ].map(([label, value]) => (
                    <div key={label}>
                        <div className="text-lg font-semibold">{value}</div>
                        <div className="text-xs text-muted-foreground">{label}</div>
                    </div>
                ))}
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto px-3 py-2.5">
                {query.error
                    ? <p className="text-warning">Không đọc được số liệu: {String(query.error)}</p>
                    : <TaskList tasks={tasks} paused={!isRunning} nameOf={(c) => names.get(c)} />}
            </div>

            <div className="flex gap-2 p-3">
                <Button variant={isRunning ? "primary" : "ghost"} className="flex-1" onClick={() => open("/dashboard")}>
                    Mở bảng điều khiển
                </Button>
                <ServiceToggle state={state} loading={loading} onToggle={() => setWorkerRunning(!isRunning)} />
            </div>
        </div>
    );
}
