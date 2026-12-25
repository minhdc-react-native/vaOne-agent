import { useState } from "react";
import type { IOverviewDay } from "../service/overviewService";
import { formatNumber } from "../lib/utils";

const dayOf = (date: string) => Number(date.slice(8, 10));
const labelOf = (date: string) => `${date.slice(8, 10)}/${date.slice(5, 7)}`;

/** Làm tròn đỉnh trục lên 1/2/5 × 10^n, chia hai nấc nguyên. */
function niceMax(value: number) {
    if (value <= 2) return 2;
    const pow = 10 ** Math.floor(Math.log10(value));
    const step = [1, 2, 4, 6, 10].find((s) => s * pow >= value) ?? 10;
    return Math.max(2, step * pow);
}

export function DailyChart({ days }: { days: IOverviewDay[] }) {
    const [hover, setHover] = useState<number | null>(null);
    const max = niceMax(Math.max(0, ...days.map((d) => d.purchase + d.sale)));
    const current = hover === null ? null : days[hover];

    return (
        <div className="flex h-full flex-col">
            <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                <h3 className="font-semibold">Hóa đơn theo ngày lập</h3>
                <div className="flex gap-3 text-xs text-muted-foreground">
                    <span className="flex items-center gap-1.5"><i className="size-2 rounded-xs bg-chart-1" />Mua vào</span>
                    <span className="flex items-center gap-1.5"><i className="size-2 rounded-xs bg-chart-2" />Bán ra</span>
                </div>
            </div>
            <p className="text-xs text-muted-foreground tabular-nums" aria-live="polite">
                {current
                    ? `${labelOf(current.date)}: mua vào ${formatNumber(current.purchase)}, bán ra ${formatNumber(current.sale)}`
                    : `14 ngày gần nhất, ${formatNumber(days.reduce((s, d) => s + d.purchase + d.sale, 0))} hóa đơn`}
            </p>
            <div className="relative mt-3 min-h-36 flex-1 pl-9 text-xs text-muted-foreground tabular-nums" onMouseLeave={() => setHover(null)}>
                <div className="absolute inset-0 bottom-5 left-9">
                    {[0, 0.5, 1].map((v) => (
                        <div key={v} className="absolute inset-x-0 border-t border-border" style={{ bottom: `${v * 100}%` }}>
                            <span className="absolute -top-2 right-full mr-2">{formatNumber(v * max)}</span>
                        </div>
                    ))}
                </div>
                <div className="absolute inset-0 left-9 flex">
                    {days.map((d, i) => (
                        <div
                            key={d.date}
                            tabIndex={0}
                            aria-label={`${labelOf(d.date)}: mua vào ${d.purchase}, bán ra ${d.sale}`}
                            onMouseEnter={() => setHover(i)}
                            onFocus={() => setHover(i)}
                            onBlur={() => setHover(null)}
                            className="flex min-w-0 flex-1 flex-col items-center rounded-sm outline-none hover:bg-muted/70 focus-visible:bg-muted"
                        >
                            <div className="flex w-3/5 max-w-4 flex-1 flex-col justify-end gap-0.5">
                                {d.sale > 0 && <i className="block rounded-t-[3px] bg-chart-2" style={{ height: `${(d.sale / max) * 100}%` }} />}
                                {d.purchase > 0 && <i className={`block bg-chart-1 ${d.sale > 0 ? "" : "rounded-t-[3px]"}`} style={{ height: `${(d.purchase / max) * 100}%` }} />}
                            </div>
                            <span className="h-5 pt-1">{dayOf(d.date)}</span>
                        </div>
                    ))}
                </div>
            </div>
        </div>
    );
}
