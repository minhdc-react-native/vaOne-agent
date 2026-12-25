import clsx from "clsx";
import { CircleCheck, Loader, Pause, Play, TriangleAlert, type LucideIcon } from "lucide-react";
import Button from "../components/Button";
import type { ServiceState } from "../hook/useOverview";
import type { TaskProgress } from "../pages/ProgressTask";
import { getProgressPercent, TASK_LABELS, taskDateText, taskTypeText } from "./ProgressTaskItem";

const STATES: Record<ServiceState, { label: string; icon: LucideIcon; className: string }> = {
    ok: { label: "Đang hoạt động", icon: CircleCheck, className: "bg-success-soft text-success" },
    syncing: { label: "Đang đồng bộ", icon: Loader, className: "bg-info-soft text-info" },
    error: { label: "Có lỗi cần xử lý", icon: TriangleAlert, className: "bg-warning-soft text-warning" },
    paused: { label: "Đã tạm dừng", icon: Pause, className: "bg-muted text-muted-foreground" },
};

export function ServiceStatus({ state, detail, loading, onToggle }: {
    state: ServiceState;
    detail: string;
    loading: boolean;
    onToggle?: () => void;
}) {
    const { label, icon: Icon, className } = STATES[state];
    return (
        <div className="flex items-center gap-2.5">
            <span className={clsx("grid size-8 shrink-0 place-items-center rounded-full", className)}>
                <Icon size={16} className={clsx(state === "syncing" && "animate-spin")} />
            </span>
            <div className="min-w-0 flex-1">
                <div className="truncate text-base font-semibold">{label}</div>
                <div className="truncate text-xs text-muted-foreground">{detail}</div>
            </div>
            {onToggle && <ServiceToggle state={state} loading={loading} onToggle={onToggle} />}
        </div>
    );
}

export function ServiceToggle({ state, loading, onToggle }: {
    state: ServiceState;
    loading: boolean;
    onToggle: () => void;
}) {
    const paused = state === "paused";
    return (
        <Button
            variant={paused ? "primary" : "ghost"}
            loading={loading}
            icon={paused ? <Play size={13} /> : <Pause size={13} />}
            onClick={onToggle}
        >
            {paused ? "Chạy lại" : "Tạm dừng"}
        </Button>
    );
}

export function TaskList({ tasks, paused, nameOf, className = "space-y-2.5" }: {
    tasks: TaskProgress[];
    paused: boolean;
    nameOf: (taxCode: string) => string | null | undefined;
    className?: string;
}) {
    if (tasks.length === 0) {
        return (
            <p className="py-1 text-muted-foreground">
                {paused
                    ? "Dịch vụ đang tạm dừng."
                    : "Không có tác vụ nào. Dịch vụ sẽ tự quét lượt kế tiếp."}
            </p>
        );
    }
    return (
        <div className={className}>
            {tasks.map((t) => {
                const percent = getProgressPercent(t);
                const date = taskDateText(t);
                // Khi quét, message cho biết ngày, trang đang tải và số hóa đơn đã nhận.
                const status = t.task === "download" && t.message ? t.message : date && `ngày ${date}`;
                const scope = [taskTypeText(t), status].filter(Boolean).join(" · ");
                return (
                    <div key={`${t.tax_code}:${t.task}`} className="min-w-0">
                        <div className="flex justify-between gap-2">
                            <span className="truncate font-medium">{TASK_LABELS[t.task]}</span>
                            <span className="shrink-0 font-semibold tabular-nums">
                                {t.total == null ? t.completed : `${t.completed}/${t.total}`}
                            </span>
                        </div>
                        <div className="truncate" title={scope}>{scope || "Đang chuẩn bị..."}</div>
                        <div className="my-1 h-1 overflow-hidden rounded-full bg-info-soft">
                            <div
                                className={clsx("h-full rounded-full bg-chart-1 transition-[width]", percent === null && "w-1/3 animate-pulse")}
                                style={percent === null ? undefined : { width: `${percent}%` }}
                            />
                        </div>
                        <div className="truncate text-xs text-muted-foreground">
                            {[t.tax_code, nameOf(t.tax_code)].filter(Boolean).join(" · ")}
                        </div>
                    </div>
                );
            })}
        </div>
    );
}
