import { useMemo, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import clsx from "clsx";
import { CircleCheck, RefreshCw, TriangleAlert } from "lucide-react";
import AppWindow, { IWindowConfig } from "../components/AppWindow";
import Button from "../components/Button";
import Input from "../components/Input";
import { ComboPopup } from "../components/Select/ComboPopup";
import { useAppStore } from "../stores/app.store";
import { DailyChart } from "../features/DailyChart";
import { ServiceStatus, TaskList } from "../features/ServiceStatus";
import { hasAuthError, sumDaily, sumTotals, useOverview } from "../hook/useOverview";
import type { IOverviewAccount } from "../service/overviewService";
import type { IInvoiceRouteState } from "../service/syncInvoicesService";
import { formatAgo, formatNumber } from "../lib/utils";

const Card = ({ className, children }: { className?: string; children: ReactNode }) => (
    <section className={clsx("min-w-0 rounded-lg border border-border bg-white p-3", className)}>{children}</section>
);

function Kpi({ label, value, note, alert }: { label: string; value: number | string; note: string; alert?: boolean }) {
    return (
        <Card className="py-2!">
            <div className="truncate text-xs text-muted-foreground">{label}</div>
            <div className={clsx("font-semibold tabular-nums", typeof value === "string" ? "truncate text-lg leading-6.5" : "text-xl", alert && "text-warning")}>
                {typeof value === "string" ? value : formatNumber(value)}
            </div>
            <div className="truncate text-xs text-muted-foreground">{note}</div>
        </Card>
    );
}

interface Issue {
    key: string;
    title: string;
    text: string;
    action: string;
    route: string;
    /** Bộ lọc mở sẵn ở trang Hóa đơn. */
    state?: IInvoiceRouteState;
}

function issuesOf(accounts: IOverviewAccount[]): Issue[] {
    const auth: Issue[] = [];
    const data: Issue[] = [];
    for (const a of accounts) {
        const base = { title: a.name || a.tax_code };
        const account = { ...base, action: "Sửa", route: `/tax-config/${encodeURIComponent(a.tax_code)}` };
        const invoices = { ...base, action: "Xem", route: `/history-invoice/${encodeURIComponent(a.tax_code)}` };
        if (a.auth_error) auth.push({ ...account, key: `${a.tax_code}:tax`, text: `Cơ quan thuế: ${a.auth_error}` });
        if (a.app_auth_error) auth.push({ ...account, key: `${a.tax_code}:app`, text: `${a.type_app}: ${a.app_auth_error}` });
        if (a.read_error) data.push({ ...invoices, key: `${a.tax_code}:read`, text: a.read_error });
        // Hai loại lỗi cần hai bộ lọc khác nhau nên tách thành hai dòng.
        if (a.counts.failed_detail > 0) data.push({
            ...invoices,
            key: `${a.tax_code}:detail`,
            text: `${formatNumber(a.counts.failed_detail)} lỗi lấy chi tiết`,
            state: { filters: { detail_status: "failed" } },
        });
        // Lỗi đẩy chỉ tính trên hóa đơn đã có chi tiết, giống cách backend đếm.
        if (a.counts.failed_upload > 0) data.push({
            ...invoices,
            key: `${a.tax_code}:upload`,
            text: `${formatNumber(a.counts.failed_upload)} lỗi đẩy lên ${a.type_app}`,
            state: { filters: { detail_status: "completed", upload_status: "failed" } },
        });
    }
    return [...auth, ...data];
}

const NO_ACCOUNTS: IOverviewAccount[] = [];
const ALL_ACCOUNTS = { tax_code: "", name: "Tất cả tài khoản" };

export default function Dashboard() {
    const navigate = useNavigate();
    const config: IWindowConfig = useMemo(() => ({ name: "dashboard" }), []);
    const { query, totals: allTotals, state, scanText, tasks, loading, isRunning, setWorkerRunning } = useOverview();

    const accounts = query.data?.accounts ?? NO_ACCOUNTS;
    const names = useMemo(() => new Map(accounts.map((a) => [a.tax_code, a.name])), [accounts]);

    // Bộ lọc ở header. Tài khoản đã bị xóa thì quay về "Tất cả".
    const savedTaxCode = useAppStore((s) => s.overviewTaxCode);
    const setTaxCode = useAppStore((s) => s.setOverviewTaxCode);
    const selected = accounts.find((a) => a.tax_code === savedTaxCode);
    const shown = useMemo(() => (selected ? [selected] : accounts), [selected, accounts]);
    const totals = useMemo(() => sumTotals(shown), [shown]);
    const daily = useMemo(() => sumDaily(shown), [shown]);
    const issues = useMemo(() => issuesOf(shown), [shown]);
    const shownTasks = selected ? tasks.filter((t) => t.tax_code === selected.tax_code) : tasks;

    // Dòng trạng thái luôn nói về cả dịch vụ, nên phải nhắc lỗi nằm ngoài bộ lọc.
    const hiddenBlocked = allTotals.blocked - totals.blocked;
    const detail = hiddenBlocked > 0
        ? `${hiddenBlocked} tài khoản khác lỗi đăng nhập`
        : tasks.length ? `${tasks.length} tác vụ đang chạy` : scanText;

    const [search, setSearch] = useState("");
    const options = useMemo(() => {
        const keyword = search.trim().toLowerCase();
        const matched = accounts
            .filter((a) => `${a.tax_code} ${a.name ?? ""}`.toLowerCase().includes(keyword))
            .map((a) => ({ tax_code: a.tax_code, name: a.name || a.tax_code }));
        return keyword ? matched : [ALL_ACCOUNTS, ...matched];
    }, [accounts, search]);

    return (
        <AppWindow
            title="Tổng quan"
            config={config}
            content={
                <>
                {accounts.length > 0 && (
                    <ComboPopup
                        value={selected ? { tax_code: selected.tax_code, name: selected.name || selected.tax_code } : ALL_ACCOUNTS}
                        data={options}
                        filedId="tax_code"
                        backdrop
                        className="h-6 w-72"
                        onSelect={(item) => {
                            setTaxCode(item.tax_code);
                            setSearch("");
                        }}
                        addToolbar={
                            <Input autoFocus placeholder="Tìm mã số thuế, tên công ty..." value={search} onChange={(e) => setSearch(e.target.value)} />
                        }
                        renderDisplay={(item) => <div className="truncate px-2 font-medium">{item?.name}</div>}
                        renderItem={(item) => (
                            <div className="w-80 px-1.5 py-0.5">
                                <div className="truncate">{item?.name}</div>
                                {item?.tax_code && item.tax_code !== item.name && <div className="text-xs text-muted-foreground">{item.tax_code}</div>}
                            </div>
                        )}
                    />
                )}
                <Button
                    variant="ghost"
                    className="h-6 px-2"
                    icon={<RefreshCw size={13} className={clsx(query.isFetching && "animate-spin")} />}
                    onClick={() => query.refetch()}
                >
                    Làm mới
                </Button>
                </>
            }
        >
            <div className="h-full w-full min-w-0 flex flex-col gap-2 overflow-y-auto bg-background p-2">
                <Card className="shrink-0">
                    <ServiceStatus
                        state={state}
                        detail={detail}
                        loading={loading}
                        onToggle={() => setWorkerRunning(!isRunning)}
                    />
                </Card>

                {query.error ? (
                    <Card className="flex items-center gap-2 text-warning">
                        <TriangleAlert size={15} className="shrink-0" />
                        <span className="min-w-0 flex-1">Không đọc được số liệu: {String(query.error)}</span>
                        <Button variant="ghost" onClick={() => query.refetch()}>Thử lại</Button>
                    </Card>
                ) : query.isPending ? (
                    <p className="p-6 text-center text-muted-foreground">Đang tải số liệu...</p>
                ) : accounts.length === 0 ? (
                    <Card className="flex flex-col items-center gap-2 py-14! text-center">
                        <div className="text-base font-semibold">Chưa có tài khoản thuế</div>
                        <p className="text-muted-foreground">Thêm tài khoản để bắt đầu tải và đồng bộ hóa đơn.</p>
                        <Button onClick={() => navigate("/tax-config")}>Thêm tài khoản</Button>
                    </Card>
                ) : (
                    <>
                        <Card className="shrink-0">
                            <h3 className="mb-1.5 font-semibold">Đang chạy</h3>
                            {/* Tác vụ đổi liên tục: giữ chiều cao tối thiểu để phần bên dưới không nhảy */}
                            <div className="min-h-17">
                                <TaskList
                                    className="grid grid-cols-2 gap-x-6 gap-y-2.5"
                                    tasks={shownTasks}
                                    paused={!isRunning}
                                    nameOf={(c) => names.get(c)}
                                />
                            </div>
                        </Card>

                        <div className="grid shrink-0 grid-cols-4 gap-2">
                            <Kpi label="Tổng hóa đơn" value={totals.total} note={selected ? `Mã số thuế ${selected.tax_code}` : `${accounts.length} tài khoản thuế`} />
                            <Kpi
                                label="Chờ xử lý"
                                value={totals.pendingDetail + totals.pendingUpload}
                                note={`${formatNumber(totals.pendingDetail)} chờ chi tiết, ${formatNumber(totals.pendingUpload)} chờ đẩy`}
                            />
                            <Kpi
                                alert={totals.failedDetail + totals.failedUpload > 0}
                                label="Hóa đơn lỗi"
                                value={totals.failedDetail + totals.failedUpload}
                                note={`${formatNumber(totals.failedDetail)} lỗi chi tiết, ${formatNumber(totals.failedUpload)} lỗi đẩy`}
                            />
                            {selected ? (
                                <Kpi
                                    label="Trạng thái tài khoản"
                                    value={!selected.enabled ? "Đã tắt" : hasAuthError(selected) ? "Lỗi đăng nhập" : "Bình thường"}
                                    alert={hasAuthError(selected)}
                                    note={selected.last_scan_at ? `Quét ${formatAgo(selected.last_scan_at)}` : "Chưa quét lần nào"}
                                />
                            ) : (
                                <Kpi alert={totals.blocked > 0} label="Lỗi đăng nhập" value={totals.blocked} note={`trên ${accounts.length} tài khoản`} />
                            )}
                        </div>

                        <div className="grid min-h-56 flex-1 grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)] gap-2">
                            <Card><DailyChart days={daily} /></Card>
                            <Card className="flex min-h-0 flex-col">
                                <h3 className="font-semibold">Cần xử lý{issues.length > 0 && ` (${issues.length})`}</h3>
                                {issues.length === 0 ? (
                                    <div className="flex flex-1 flex-col items-center justify-center gap-1.5 text-muted-foreground">
                                        <CircleCheck size={20} className="text-success" />
                                        Không có việc cần xử lý
                                    </div>
                                ) : (
                                    <ul className="-mr-1 mt-1 min-h-0 flex-1 divide-y divide-border overflow-y-auto pr-1">
                                        {issues.map((issue) => (
                                            <li key={issue.key} className="flex items-center gap-2 py-1.5">
                                                <TriangleAlert size={14} className="shrink-0 text-warning" />
                                                <div className="min-w-0 flex-1">
                                                    <div className="truncate font-medium" title={issue.title}>{issue.title}</div>
                                                    <div className="line-clamp-2 text-xs text-muted-foreground" title={issue.text}>{issue.text}</div>
                                                </div>
                                                <Button variant="ghost" className="h-6 px-2" onClick={() => navigate(issue.route, { state: issue.state })}>{issue.action}</Button>
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </Card>
                        </div>
                    </>
                )}
            </div>
        </AppWindow>
    );
}
