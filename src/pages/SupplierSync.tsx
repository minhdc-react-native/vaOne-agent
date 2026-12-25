import { useEffect, useMemo, useState } from "react";
import { ChevronRight, RefreshCw, RotateCcw, Square, TriangleAlert } from "lucide-react";
import AppWindow, { IWindowConfig } from "../components/AppWindow";
import Button from "../components/Button";
import StatusBadge, { type StatusType } from "../components/StatusBadge";
import { INVOICE_TYPE_LABELS } from "../features/ProgressTaskItem";
import { cancelSupplierSync, isRunning, retrySupplierSync, useSupplierSession, useSupplierSyncs, type ISupplierSession, type ISupplierSync } from "../hook/useSupplierSyncs";
import { formatNumber } from "../lib/utils";
import { syncSettingsService } from "../service/syncSettingsService";

type Source = ISupplierSync["source"];

const SOURCE_NAMES: Record<Source, string> = {
    "M-SMI": "M-SMI",
    "M-INVOICE": "Hóa đơn điện tử",
    "SAVE-INVOICE": "SaveInvoice",
};

const PROVIDERS: { name: string; logo: string; sources: Source[] }[] = [
    { name: "M-Invoice", logo: "/m-invoice.png", sources: ["M-SMI", "M-INVOICE"] },
    { name: "SaveInvoice", logo: "/save-invoice.png", sources: ["SAVE-INVOICE"] },
];

const STATUSES: Record<ISupplierSync["status"], { type: StatusType; label: string }> = {
    waitingLogin: { type: "warning", label: "Chờ đăng nhập" },
    fetching: { type: "progress", label: "Đang tải về" },
    saving: { type: "progress", label: "Đang gửi sang web" },
    waitingWeb: { type: "warning", label: "Chờ mở web" },
    done: { type: "success", label: "Hoàn thành" },
    cancelled: { type: "draft", label: "Đã dừng" },
    partial: { type: "warning", label: "Xong, có lỗi" },
    failed: { type: "danger", label: "Thất bại" },
};

const ERRORS: Record<NonNullable<ISupplierSync["errorCode"]>, string> = {
    LOGIN_EXPIRED: "Phiên đăng nhập bị từ chối. Bấm Đồng bộ lại trên web để đăng nhập lại.",
    CONFIG: "Không đăng nhập được M-Invoice. Kiểm tra Cài đặt → Cấu hình hóa đơn trên web.",
    FETCH: "Không tải được hóa đơn từ nhà cung cấp.",
    SAVE: "Web không lưu được hóa đơn nên đã dừng.",
};

const formatDay = (day: string) => day.split("-").reverse().join("/");
const formatTime = (time: string) => new Date(time).toLocaleString("vi-VN", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

function SyncCard({ sync }: { sync: ISupplierSync }) {
    const [busy, setBusy] = useState(false);
    const [actionError, setActionError] = useState<string | null>(null);
    const { source, status, total, found, saved, failed, skipped, failures, retryable, batches, batchSize, errorCode, error } = sync;
    const name = SOURCE_NAMES[source];
    const running = isRunning(sync);
    const sent = saved + failed;
    const percent = total ? Math.round((sent / total) * 100) : null;
    // Đổi trạng thái là lệnh đã có tác dụng.
    useEffect(() => { setBusy(false); setActionError(null); }, [status]);
    const run = (action: Promise<unknown>) => {
        setBusy(true);
        setActionError(null);
        action.catch((err) => {
            console.error("[supplier sync]", err);
            setActionError(String(err));
            setBusy(false);
        });
    };
    const batchCount = total && batchSize ? Math.max(batches, Math.ceil(total / batchSize)) : null;

    return (
        <li className="flex min-w-0 flex-col rounded-lg border border-border bg-white p-3 shadow-xs">
            <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                    <div className="font-semibold">{INVOICE_TYPE_LABELS[sync.invoiceType]}</div>
                    <div className="text-xs text-muted-foreground tabular-nums">{formatDay(sync.fromDate)} – {formatDay(sync.toDate)}</div>
                </div>
                <StatusBadge {...STATUSES[status]} className="shrink-0" />
            </div>
            <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-xs">
                {[
                    ["Nguồn", name],
                    ["Tài khoản", sync.account],
                    ["Cửa hàng", `${sync.storeCode || "vaShop"} · MST ${sync.taxCode}`],
                    ["Thời gian", [formatTime(sync.startedAt), sync.finishedAt && formatTime(sync.finishedAt)].filter(Boolean).join(" – ")],
                ].filter(([, value]) => value).map(([label, value]) => (
                    <div key={label} className="contents">
                        <dt className="text-muted-foreground">{label}</dt>
                        <dd className="truncate tabular-nums" title={value}>{value}</dd>
                    </div>
                ))}
            </dl>

            {running && (
                <div
                    role="progressbar"
                    aria-label={`Tiến độ ${name}`}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={percent ?? undefined}
                    className="mt-2.5 h-1.5 overflow-hidden rounded-full bg-gray-200"
                >
                    <div
                        className={`h-full rounded-full bg-blue-500 transition-all duration-300 ${percent === null ? "w-1/3 animate-pulse" : ""}`}
                        style={percent === null ? undefined : { width: `${percent}%` }}
                    />
                </div>
            )}

            <div className="mt-2 flex flex-wrap gap-x-4 gap-y-1 border-t border-border pt-2 text-xs text-muted-foreground tabular-nums empty:hidden">
                {total === null && !found
                    ? status === "fetching" && <span>Đang tải hóa đơn từ nhà cung cấp...</span>
                    : <>
                        <span>Đã lưu <b className="text-foreground">{formatNumber(saved)}/{formatNumber(total ?? found)}</b> hóa đơn{total === null && running && ", đang tải thêm"}</span>
                        {failed > 0 && <span className="font-medium text-red-600">Lỗi {formatNumber(failed)}</span>}
                        {skipped > 0 && <span title="Chưa ký hoặc không phải hóa đơn điện tử">Bỏ qua {formatNumber(skipped)} chưa ký</span>}
                        {batchCount !== null && <span>Lô {formatNumber(batches)}/{formatNumber(batchCount)}, mỗi lô {batchSize} hóa đơn</span>}
                    </>}
            </div>

            {status === "waitingLogin" && <p className="mt-2 text-xs">Đăng nhập nhà cung cấp trong cửa sổ vừa mở để bắt đầu.</p>}
            {status === "waitingWeb" && <p className="mt-2 text-xs">Trang web vaShop đã đóng. Mở lại trang trong 10 phút để tiếp tục.</p>}
            {(errorCode || error || actionError) && (
                <div className="mt-2 flex gap-1.5 text-xs text-red-600">
                    <TriangleAlert size={14} className="mt-px shrink-0" />
                    <span className="min-w-0 break-words">
                        {actionError ?? [errorCode && ERRORS[errorCode], error && (errorCode ? `Chi tiết: ${error}` : error)].filter(Boolean).join(" ")}
                    </span>
                </div>
            )}
            {failures.length > 0 && (
                <details className="mt-2 text-xs">
                    <summary className="w-fit cursor-pointer font-medium text-red-600">Xem hóa đơn lỗi</summary>
                    <ul className="mt-1 max-h-48 overflow-y-auto rounded border border-border">
                        {failures.map((item, index) => (
                            <li key={index} className="flex gap-3 border-b border-border px-2 py-1 last:border-b-0">
                                <span className="w-24 shrink-0 font-medium tabular-nums">{item.serial || "–"} · {item.number || "–"}</span>
                                <span className="min-w-0 break-words text-muted-foreground">{item.error}</span>
                            </li>
                        ))}
                    </ul>
                    {failed > failures.length && <p className="mt-1 text-muted-foreground">Còn {formatNumber(failed - failures.length)} hóa đơn lỗi khác.</p>}
                </details>
            )}
            {(running || status === "waitingLogin" || retryable > 0) && (
                <div className="flex justify-end pt-2">
                    {retryable > 0 ? (
                        <Button variant="ghost" icon={<RotateCcw size={12} />} loading={busy} onClick={() => run(retrySupplierSync(sync.id))}>
                            Gửi lại {formatNumber(retryable)} hóa đơn
                        </Button>
                    ) : (
                        <Button variant="ghost" icon={<Square size={12} />} loading={busy} onClick={() => run(cancelSupplierSync(sync.id))}>
                            Dừng
                        </Button>
                    )}
                </div>
            )}
        </li>
    );
}

/** Một nhánh của cây: nhà cung cấp, bên trong là các lượt gần nhất dạng thẻ. */
function ProviderNode({ name, logo, syncs, limit, session }: {
    name: string;
    logo: string;
    syncs: ISupplierSync[];
    limit: number | null;
    /** Phiên đang đăng nhập của nhà cung cấp này. */
    session: ISupplierSession | null;
}) {
    const [open, setOpen] = useState(true);
    const running = syncs.filter(isRunning).length;
    return (
        <li>
            <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen(!open)}
                className="flex w-full cursor-pointer items-center gap-2.5 rounded-lg border border-border bg-white px-3 py-2 text-left hover:bg-gray-50 focus:outline-none focus-visible:ring-1 focus-visible:ring-gray-400"
            >
                <ChevronRight size={16} className={`shrink-0 text-muted-foreground transition-transform ${open ? "rotate-90" : ""}`} />
                <img src={logo} alt="" className="h-8 w-12 shrink-0 object-contain" />
                <span className="min-w-0 flex-1">
                    <span className="block font-semibold">{name}</span>
                    {session && (
                        <span className="block truncate text-xs text-muted-foreground">
                            {[session.source !== "SAVE-INVOICE" && SOURCE_NAMES[session.source], `Tài khoản ${session.username}`, `MST ${session.taxCode}`].filter(Boolean).join(" · ")}
                        </span>
                    )}
                </span>
                <StatusBadge type={session ? "success" : "draft"} label={session ? "Đang đăng nhập" : "Chưa đăng nhập"} className="shrink-0" />
                {running > 0 && <StatusBadge type="progress" label="Đang đồng bộ" />}
                <span className="text-xs text-muted-foreground tabular-nums">{syncs.length}{limit !== null && `/${limit}`} lượt</span>
            </button>
            {open && (
                <div className="ml-5 border-l border-gray-300 pt-2 pb-1 pl-4">
                    {syncs.length ? (
                        <ul className="grid grid-cols-[repeat(auto-fill,minmax(19rem,1fr))] items-start gap-2">
                            {syncs.map((sync) => <SyncCard key={sync.id} sync={sync} />)}
                        </ul>
                    ) : (
                        <p className="py-1 text-xs text-muted-foreground">Chưa có lượt đồng bộ nào.</p>
                    )}
                </div>
            )}
        </li>
    );
}

/** Theo dõi các lượt đồng bộ hóa đơn nhà cung cấp do web vaShop yêu cầu. */
export default function SupplierSync() {
    const config: IWindowConfig = useMemo(() => ({ name: "supplierSync" }), []);
    const { syncs, error } = useSupplierSyncs();
    const session = useSupplierSession();
    const [limit, setLimit] = useState<number | null>(null);
    useEffect(() => {
        syncSettingsService.get()
            .then((view) => setLimit(view.current.supplier_history_limit))
            .catch((err) => console.error("[supplier sync]", err));
    }, []);

    return (
        <AppWindow title="Đồng bộ hóa đơn nhà cung cấp" config={config}>
            <div className="h-full w-full min-w-0 overflow-y-auto bg-background p-2 text-sm">
                {syncs && (syncs.length || session) ? (
                    <>
                        <ul className="flex flex-col gap-2">
                            {PROVIDERS.map(({ name, logo, sources }) => (
                                <ProviderNode key={name} name={name} logo={logo} limit={limit}
                                    session={session && sources.includes(session.source) ? session : null}
                                    syncs={syncs.filter((sync) => sources.includes(sync.source))} />
                            ))}
                        </ul>
                        {limit !== null && (
                            <p className="px-1 pt-2 text-xs text-muted-foreground">
                                Mỗi nhà cung cấp giữ {limit} lượt gần nhất. Đổi số lượt trong Cài đặt.
                            </p>
                        )}
                    </>
                ) : error ? (
                    <p className="p-6 text-center text-red-600">Không đọc được danh sách: {error}</p>
                ) : !syncs ? (
                    <p className="p-6 text-center text-muted-foreground">Đang tải...</p>
                ) : (
                    <div className="flex flex-col items-center gap-2 rounded-lg border border-border bg-white px-6 py-14 text-center">
                        <RefreshCw size={24} className="text-muted-foreground" />
                        <div className="text-base font-semibold">Chưa có lượt đồng bộ nào</div>
                        <p className="max-w-md text-muted-foreground">
                            Trên web vaShop, vào phân hệ Hóa đơn và bấm Đồng bộ hóa đơn. Tiến độ và lịch sử sẽ hiện tại đây.
                        </p>
                    </div>
                )}
            </div>
        </AppWindow>
    );
}
