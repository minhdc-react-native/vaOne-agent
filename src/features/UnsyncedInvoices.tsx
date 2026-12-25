import { useEffect, useRef, useState } from "react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import { formatDate } from "../api/services/tct.service";
import Button from "../components/Button";
import Checkbox from "../components/Checkbox";
import { ComboPopup } from "../components/Select/ComboPopup";
import { showNotification } from "../lib/notification";
import { formatNumber } from "../lib/utils";
import { webAppErrorText, webAppService, type IInvoiceKey, type IWebApp } from "../service/webAppService";
import { InvoiceDateRange, isRangeReversed, type DateRange } from "./InvoiceDateRange";
import { mapInvoiceType } from "./invoiceLabels";

const PAGE_SIZE = 100;
const TYPES = Object.entries(mapInvoiceType).map(([id, label]) => ({ id: Number(id), label }));
const TH = "sticky top-0 z-10 bg-gray-100 px-2 py-1 font-medium whitespace-nowrap";
const TD = "px-2 py-1 whitespace-nowrap";

const rowKey = (row: IInvoiceKey) => `${row.invoiceType}|${row.invoiceKey}`;

/** Hóa đơn chưa đồng bộ của một web app; web app đang mở là nơi lưu hóa đơn. */
export function UnsyncedInvoices({ app, onRunningChange }: { app: IWebApp; onRunningChange: (running: boolean) => void }) {
    const queryClient = useQueryClient();
    const [range, setRange] = useState<DateRange>({});
    const [invoiceType, setInvoiceType] = useState<number>();
    const [page, setPage] = useState(1);
    const [selected, setSelected] = useState<Set<string>>(new Set());
    const [progress, setProgress] = useState<{ done: number; total: number; restMs?: number } | null>(null);
    const cancelled = useRef(false);
    const running = progress !== null;

    // Rời trang thì dừng sau lô đang lưu. StrictMode chạy effect hai lần nên phải đặt lại cờ.
    useEffect(() => {
        cancelled.current = false;
        return () => { cancelled.current = true; };
    }, []);

    const filter = { invoiceType, fromDate: range.from, toDate: range.to };
    const { data, error, isFetching } = useQuery({
        // Kèm số chưa đồng bộ để tải lại khi số liệu của web app thay đổi.
        queryKey: ["unsynced-invoices", app.taxCode, filter, page, app.stats?.unsynced],
        queryFn: () => webAppService.unsynced(app.taxCode, filter, page, PAGE_SIZE),
        placeholderData: keepPreviousData,
        staleTime: 0,
    });
    const rows = data?.items ?? [];
    const total = data?.total ?? 0;
    const totalPages = Math.max(1, Math.ceil(total / PAGE_SIZE));

    // Các trang cuối vừa được đồng bộ hết.
    useEffect(() => {
        if (page > totalPages && !isFetching) setPage(totalPages);
    }, [page, totalPages, isFetching]);

    const goTo = (next: number) => {
        setPage(next);
        setSelected(new Set());
    };

    const picked = rows.filter((row) => selected.has(rowKey(row)));
    const allPicked = rows.length > 0 && picked.length === rows.length;
    const autoSync = !app.stats?.webCanSync;
    const canSync = !autoSync && !running && !isFetching && !error && total > 0 && !isRangeReversed(range);

    const toggle = (key: string, checked: boolean) => setSelected((current) => {
        const next = new Set(current);
        if (checked) next.add(key);
        else next.delete(key);
        return next;
    });

    const handleSync = async () => {
        cancelled.current = false;
        onRunningChange(true);
        setProgress({ done: 0, total: picked.length || total });
        try {
            const keys = picked.length
                ? picked.map(({ invoiceType, invoiceKey }) => ({ invoiceType, invoiceKey }))
                : await webAppService.unsyncedKeys(app.taxCode, filter);
            const result = await webAppService.sync(app, keys, {
                isCancelled: () => cancelled.current,
                onProgress: (done, restMs) => setProgress({ done, total: keys.length, restMs }),
            });
            showNotification(result.failed
                ? { type: "error", message: `Đã đồng bộ ${result.saved} hóa đơn, ${result.failed} hóa đơn lỗi: ${result.error}` }
                : { type: "success", message: `Đã đồng bộ ${result.saved} hóa đơn` });
        } catch (err) {
            showNotification({ type: "error", message: `Dừng đồng bộ: ${webAppErrorText(err)}` });
        } finally {
            setSelected(new Set());
            setProgress(null);
            onRunningChange(false);
            // Các lô trước khi lỗi vẫn đã được lưu.
            queryClient.invalidateQueries({ queryKey: ["web-apps"] });
            queryClient.invalidateQueries({ queryKey: ["unsynced-invoices"] });
        }
    };

    return (
        <section className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border bg-white">
            <div className="flex shrink-0 items-center gap-2 border-b border-border px-3 py-1.5">
                <h3 className="min-w-0 flex-1 truncate font-semibold">
                    Hóa đơn chưa đồng bộ ({formatNumber(total)})
                </h3>
                {progress && (
                    <>
                        <span role="status" className="text-muted-foreground tabular-nums">
                            Đang đồng bộ {progress.done}/{progress.total}{!!progress.restMs && `, nghỉ ${progress.restMs / 1000} giây`}. Rời trang này sẽ dừng.
                        </span>
                        <Button variant="ghost" onClick={() => { cancelled.current = true; }}>Dừng</Button>
                    </>
                )}
                <Button icon={<RefreshCw size={13} />} loading={running} disabled={!canSync} onClick={handleSync}>
                    {picked.length ? `Đồng bộ ${picked.length} hóa đơn đã chọn` : "Đồng bộ tất cả"}
                </Button>
            </div>
            {autoSync && (
                <p className="shrink-0 bg-info-soft px-3 py-1.5 text-info">
                    Mã số thuế này đang bật tự động đồng bộ nên không cần đồng bộ thủ công. Muốn tự chọn hóa đơn, tắt tự động đồng bộ ở trang Tài khoản.
                </p>
            )}
            <fieldset disabled={running} className={running ? "pointer-events-none opacity-60" : undefined}>
                <div className="px-3 py-1.5">
                    <InvoiceDateRange
                        value={range}
                        onChange={(next) => { setRange(next); goTo(1); }}
                        action={
                            <ComboPopup
                                value={TYPES.find((type) => type.id === invoiceType)}
                                data={TYPES}
                                className="h-7 w-36"
                                onClear={() => { setInvoiceType(undefined); goTo(1); }}
                                onSelect={(type) => { setInvoiceType(type.id); goTo(1); }}
                                renderItem={(type) => <div className="truncate px-2">{type?.label ?? "Tất cả loại"}</div>}
                            />
                        }
                    />
                </div>
            </fieldset>

            <div className="min-h-0 flex-1 overflow-auto border-t border-border">
                <table className="w-full border-collapse text-left">
                    <thead>
                        <tr>
                            <th className={TH}>
                                <Checkbox
                                    checked={allPicked}
                                    disabled={autoSync || running || rows.length === 0}
                                    onChange={(checked) => setSelected(new Set(checked ? rows.map(rowKey) : []))}
                                />
                            </th>
                            <th className={TH}>Phân loại</th>
                            <th className={TH}>Ký hiệu</th>
                            <th className={`${TH} text-right`}>Số HĐ</th>
                            <th className={`${TH} text-center`}>Ngày lập</th>
                            <th className={TH}>MST bán/mua</th>
                            <th className={TH}>Tên người bán/mua</th>
                            <th className={`${TH} text-right`}>Tổng tiền</th>
                            <th className={TH}>Lỗi lần trước</th>
                        </tr>
                    </thead>
                    <tbody>
                        {rows.map((row) => {
                            const key = rowKey(row);
                            return (
                                <tr key={key} className="border-t border-gray-100 hover:bg-gray-50">
                                    <td className={TD}>
                                        <Checkbox
                                            checked={selected.has(key)}
                                            disabled={autoSync || running}
                                            onChange={(checked) => toggle(key, checked)}
                                        />
                                    </td>
                                    <td className={TD}>{mapInvoiceType[row.invoiceType]}</td>
                                    <td className={TD}>{row.khhdon ?? "—"}</td>
                                    <td className={`${TD} text-right tabular-nums`}>{row.shdon ?? "—"}</td>
                                    <td className={`${TD} text-center`}>{formatDate(row.invoiceDate)}</td>
                                    <td className={TD}>{row.partnerTaxCode}</td>
                                    <td className={`${TD} max-w-60 truncate`} title={row.partnerName ?? undefined}>{row.partnerName}</td>
                                    <td className={`${TD} text-right tabular-nums`}>{formatNumber(row.tgtttbso)}</td>
                                    <td className={`${TD} max-w-48 truncate text-warning`} title={row.uploadError ?? undefined}>{row.uploadError}</td>
                                </tr>
                            );
                        })}
                        {rows.length === 0 && (
                            <tr>
                                <td colSpan={9} className="py-10 text-center text-muted-foreground">
                                    {error
                                        ? `Không đọc được hóa đơn: ${webAppErrorText(error)}`
                                        : isFetching ? "Đang tải..." : "Không có hóa đơn chưa đồng bộ"}
                                </td>
                            </tr>
                        )}
                    </tbody>
                </table>
            </div>

            <div className="flex shrink-0 items-center justify-between border-t border-border px-3 py-1">
                <span className="text-xs text-muted-foreground">Trang {page} / {totalPages}</span>
                <div className="flex gap-2">
                    <Button aria-label="Trang trước" iconOnly variant="ghost" icon={<ChevronLeft size={15} />}
                        disabled={running || page <= 1} onClick={() => goTo(page - 1)} />
                    <Button aria-label="Trang sau" iconOnly variant="ghost" icon={<ChevronRight size={15} />}
                        disabled={running || page >= totalPages} onClick={() => goTo(page + 1)} />
                </div>
            </div>
        </section>
    );
}
