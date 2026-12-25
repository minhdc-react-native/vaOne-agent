import { useMemo, useRef, useState } from "react";
import clsx from "clsx";
import { ChevronDown, CircleCheck, X } from "lucide-react";
import { formatDate } from "../api/services/tct.service";
import Button from "../components/Button";
import PopupPosition from "../components/PopupPosition";
import StatusBadge, { StatusType } from "../components/StatusBadge";
import { ISyncDay } from "../service/syncInvoicesService";

const mapInvoiceType: Record<number, string> = {
    1: "Mua vào",
    2: "Bán ra",
    3: "Mua vào MTT",
    4: "Bán ra MTT"
}

const mapStatus: Record<string, StatusType> = {
    pending: "pending",
    running: "continue",
    completed: "success",
    failed: "danger"
}
const mapStatusLabel: Record<string, string> = {
    pending: "Chờ quét",
    running: "Đang quét",
    completed: "Hoàn thành",
    failed: "Lỗi"
}

const isFailed = (day: ISyncDay) => day.list_status === "failed";

interface SyncDaysErrorPopupProps {
    days: ISyncDay[];
    loading?: boolean;
}

/** Nút và popup liệt kê các ngày chưa quét xong; ngày lỗi xếp trước, kèm nội dung lỗi. */
export function SyncDaysErrorPopup({ days, loading = false }: SyncDaysErrorPopupProps) {
    const triggerRef = useRef<HTMLButtonElement>(null);
    const [open, setOpen] = useState(false);

    // Backend trả cả ngày đang chờ/đang quét nên phải tách riêng khỏi số ngày lỗi.
    const { sorted, failedCount } = useMemo(() => {
        const failed = days.filter(isFailed);
        return {
            sorted: [...failed, ...days.filter((day) => !isFailed(day))],
            failedCount: failed.length,
        };
    }, [days]);
    const waitingCount = days.length - failedCount;

    return (
        <>
            <button
                ref={triggerRef}
                type="button"
                aria-haspopup="dialog"
                aria-expanded={open}
                onClick={() => setOpen((prev) => !prev)}
                className={clsx(
                    "flex h-7 cursor-pointer items-center gap-1.5 rounded-md border px-2.5 transition-colors",
                    "focus:outline-none focus-visible:ring-2 focus-visible:ring-gray-300",
                    failedCount > 0
                        ? "border-warning/30 bg-warning-soft text-warning hover:border-warning/60"
                        : "border-border hover:bg-muted",
                )}
            >
                Lỗi đồng bộ theo ngày
                <span className="font-semibold tabular-nums">{failedCount}</span>
                <ChevronDown size={14} className={clsx("transition-transform", open && "rotate-180")} />
            </button>

            <PopupPosition
                dropdownRef={triggerRef as React.RefObject<HTMLElement>}
                isOpen={open}
                placement="bottom-end"
                onClose={() => setOpen(false)}
                className="overflow-hidden rounded-lg!"
            >
                <div role="dialog" aria-label="Lỗi đồng bộ theo ngày" className="w-110 text-sm text-foreground">
                    <div className="flex items-center gap-2 border-b border-border py-1.5 pr-2 pl-3">
                        <div className="min-w-0 flex-1">
                            <div className="font-semibold">Lỗi đồng bộ theo ngày</div>
                            <div className="text-xs text-muted-foreground">
                                {failedCount} lượt lỗi · {waitingCount} lượt đang chờ hoặc đang quét
                            </div>
                        </div>
                        <Button
                            iconOnly
                            variant="ghost"
                            aria-label="Đóng"
                            className="border-0"
                            icon={<X size={15} />}
                            onClick={() => setOpen(false)}
                        />
                    </div>

                    {sorted.length === 0 ? (
                        <div className="flex flex-col items-center gap-1.5 px-4 py-8 text-muted-foreground">
                            {loading ? "Đang tải..." : (
                                <>
                                    <CircleCheck size={22} className="text-success" />
                                    Các ngày đều đã quét xong
                                </>
                            )}
                        </div>
                    ) : (
                        <ul className="max-h-72 divide-y divide-border overflow-y-auto">
                            {sorted.map((day) => (
                                <li
                                    key={`${day.sync_date}-${day.invoice_type}`}
                                    className="grid grid-cols-[72px_1fr_auto] items-center gap-x-3 px-3 py-2"
                                >
                                    <span className="font-medium tabular-nums">{formatDate(day.sync_date)}</span>
                                    <span className="text-muted-foreground">{mapInvoiceType[day.invoice_type]}</span>
                                    <StatusBadge
                                        type={mapStatus[day.list_status]}
                                        label={mapStatusLabel[day.list_status]}
                                    />
                                    {day.last_error && (
                                        <p className="col-span-2 col-start-2 mt-0.5 text-xs break-words text-warning select-text">
                                            {day.last_error}
                                        </p>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
            </PopupPosition>
        </>
    );
}
