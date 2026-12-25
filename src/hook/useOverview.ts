import { useEffect, useMemo, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { overviewService, type IOverviewAccount, type IOverviewDay } from "../service/overviewService";
import type { TaskProgress } from "../pages/ProgressTask";
import { useTauriEvent } from "./useTauriEvent";
import { useSyncTasks } from "./useSyncTasks";
import { usePauseTaxSyncWorker } from "./usePauseTaxSyncWorker";
import { formatAgo } from "../lib/utils";

export type ServiceState = "ok" | "syncing" | "error" | "paused";

export const hasAuthError = (a: IOverviewAccount) => !!(a.auth_error || a.app_auth_error);

export function sumTotals(accounts: IOverviewAccount[]) {
    const t = {
        total: 0, pendingDetail: 0, pendingUpload: 0,
        failedDetail: 0, failedUpload: 0, blocked: 0,
        lastScan: null as string | null,
    };
    for (const a of accounts) {
        t.total += a.counts.total;
        t.pendingDetail += a.counts.pending_detail;
        t.pendingUpload += a.counts.pending_upload;
        t.failedDetail += a.counts.failed_detail;
        t.failedUpload += a.counts.failed_upload;
        if (hasAuthError(a)) t.blocked += 1;
        if (a.enabled && a.last_scan_at && (!t.lastScan || a.last_scan_at > t.lastScan)) {
            t.lastScan = a.last_scan_at;
        }
    }
    return t;
}

/** Cộng số hóa đơn theo ngày của nhiều tài khoản (backend trả cùng một dãy ngày). */
export function sumDaily(accounts: IOverviewAccount[]): IOverviewDay[] {
    const days = accounts[0]?.daily.map((d) => ({ ...d })) ?? [];
    for (const a of accounts.slice(1)) {
        a.daily.forEach((d, i) => {
            days[i].purchase += d.purchase;
            days[i].sale += d.sale;
        });
    }
    return days;
}

const REFRESH_THROTTLE = 2000;

/** Trạng thái dịch vụ + số liệu tổng hợp, dùng chung cho popup và trang Tổng quan. */
export function useOverview(active = true) {
    const worker = usePauseTaxSyncWorker();
    const tasks = useSyncTasks();
    const query = useQuery({
        queryKey: ["overview"],
        queryFn: overviewService.get,
        enabled: active,
        staleTime: 0,
        refetchInterval: 30_000,
    });
    const { refetch } = query;

    // Tác vụ có thể kết thúc dồn dập: gộp lại để không quét database liên tục.
    const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
    const refreshSoon = () => {
        if (!active || timer.current) return;
        timer.current = setTimeout(() => {
            timer.current = undefined;
            refetch();
        }, REFRESH_THROTTLE);
    };
    useEffect(() => () => {
        clearTimeout(timer.current);
        timer.current = undefined;
    }, []);
    useTauriEvent<TaskProgress>("tax-sync-progress", (p) => {
        if (p.status !== "running") refreshSoon();
    });

    const totals = useMemo(() => sumTotals(query.data?.accounts ?? []), [query.data]);

    const state: ServiceState = !worker.isRunning
        ? "paused"
        : totals.blocked > 0
            ? "error"
            : tasks.length > 0
                ? "syncing"
                : "ok";

    const noneEnabled = !!query.data && !query.data.accounts.some((a) => a.enabled);
    const scanText = noneEnabled
        ? "Chưa có tài khoản nào được kích hoạt"
        : totals.lastScan
        ? `Quét gần nhất: ${formatAgo(totals.lastScan)}`
        : "Chưa quét lần nào";

    return { ...worker, tasks, query, totals, state, scanText };
}
