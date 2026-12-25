import type { ReactNode } from "react";
import clsx from "clsx";
import { DateInput } from "../components/Date/DateInput";

export type DateRange = { from?: string; to?: string };

const toIso = (date: Date) => {
    const pad = (value: number) => String(value).padStart(2, "0");
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
};

const PRESETS: { label: string; range: (now: Date) => [Date, Date] }[] = [
    { label: "Hôm nay", range: (now) => [now, now] },
    { label: "7 ngày", range: (now) => [new Date(now.getFullYear(), now.getMonth(), now.getDate() - 6), now] },
    { label: "Tháng này", range: (now) => [new Date(now.getFullYear(), now.getMonth(), 1), now] },
    {
        label: "Tháng trước",
        range: (now) => [
            new Date(now.getFullYear(), now.getMonth() - 1, 1),
            new Date(now.getFullYear(), now.getMonth(), 0),
        ],
    },
    { label: "Quý này", range: (now) => [new Date(now.getFullYear(), Math.floor(now.getMonth() / 3) * 3, 1), now] },
];

export const isRangeReversed = ({ from, to }: DateRange) => !!from && !!to && from > to;

interface InvoiceDateRangeProps {
    value: DateRange;
    onChange: (range: DateRange) => void;
    /** Nút đặt ở cuối hàng. */
    action?: ReactNode;
}

export function InvoiceDateRange({ value, onChange, action }: InvoiceDateRangeProps) {
    const now = new Date();

    return (
        <div className="flex h-7 items-center gap-2">
            <span className="shrink-0 text-muted-foreground">Từ ngày</span>
            <div className="w-30 shrink-0">
                <DateInput value={value.from ?? ""} onChange={(from) => onChange({ ...value, from: from || undefined })} />
            </div>
            <span className="shrink-0 text-muted-foreground">đến</span>
            <div className="w-30 shrink-0">
                <DateInput value={value.to ?? ""} onChange={(to) => onChange({ ...value, to: to || undefined })} />
            </div>

            {isRangeReversed(value) ? (
                <span role="alert" className="min-w-0 flex-1 truncate text-warning">
                    Từ ngày đang sau đến ngày
                </span>
            ) : (
                <div className="flex min-w-0 flex-1 items-center gap-1">
                    {PRESETS.map((preset) => {
                        const [from, to] = preset.range(now).map(toIso);
                        const active = value.from === from && value.to === to;
                        return (
                            <button
                                key={preset.label}
                                type="button"
                                aria-pressed={active}
                                onClick={() => onChange({ from, to })}
                                className={clsx(
                                    "h-6 cursor-pointer rounded-full px-2 whitespace-nowrap transition-colors",
                                    "focus:outline-none focus-visible:ring-2 focus-visible:ring-gray-300",
                                    active
                                        ? "bg-primary-soft font-medium text-primary"
                                        : "text-muted-foreground hover:bg-muted hover:text-foreground",
                                )}
                            >
                                {preset.label}
                            </button>
                        );
                    })}
                </div>
            )}

            {action}
        </div>
    );
}
