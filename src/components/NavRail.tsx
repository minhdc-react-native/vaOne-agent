import { useQuery } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router-dom";
import clsx from "clsx";
import { Building2, FileText, LayoutDashboard, MonitorSmartphone, Settings, type LucideIcon } from "lucide-react";
import { useWebAppsChanged } from "../hook/useWebAppsChanged";
import { webAppService, type INavCounts } from "../service/webAppService";

const ITEMS: { route: string; label: string; icon: LucideIcon; count?: keyof INavCounts; countLabel?: string }[] = [
    { route: "/dashboard", label: "Tổng quan", icon: LayoutDashboard },
    { route: "/tax-config", label: "Tài khoản", icon: Building2, count: "accounts", countLabel: "tài khoản" },
    { route: "/history-invoice", label: "Hóa đơn", icon: FileText },
    { route: "/web-apps", label: "Web app", icon: MonitorSmartphone, count: "webApps", countLabel: "đang kết nối" },
    { route: "/settings", label: "Cài đặt", icon: Settings },
];

/** Thanh điều hướng của cửa sổ chính. */
export function NavRail() {
    const navigate = useNavigate();
    const { pathname } = useLocation();
    const { data: counts, refetch } = useQuery({
        queryKey: ["nav-counts"],
        queryFn: webAppService.counts,
        staleTime: 0,
    });
    useWebAppsChanged(refetch);

    return (
        <nav aria-label="Điều hướng" className="flex w-19 shrink-0 flex-col gap-1 border-r border-border bg-white p-1.5">
            {ITEMS.map(({ route, label, icon: Icon, count, countLabel }) => {
                const active = pathname.startsWith(route);
                const value = count && counts?.[count];
                return (
                    <button
                        key={route}
                        type="button"
                        aria-current={active ? "page" : undefined}
                        onClick={() => !active && navigate(route)}
                        className={clsx(
                            "flex cursor-pointer flex-col items-center gap-1 rounded-md py-2 text-xs font-medium whitespace-nowrap",
                            "outline-none focus-visible:ring-2 focus-visible:ring-primary/40",
                            active ? "bg-primary-soft text-primary" : "text-muted-foreground hover:bg-muted hover:text-foreground",
                        )}
                    >
                        <span className="relative">
                            <Icon size={17} />
                            {value !== undefined && (
                                <span
                                    aria-label={`${value} ${countLabel}`}
                                    className={clsx(
                                        "absolute -top-1.5 left-3.5 h-4 min-w-4 rounded-full px-1 text-center text-[10px] leading-4 font-semibold tabular-nums ring-2 ring-white",
                                        value > 0 ? "bg-primary text-white" : "bg-border text-muted-foreground",
                                    )}
                                >
                                    {value > 99 ? "99+" : value}
                                </span>
                            )}
                        </span>
                        {label}
                    </button>
                );
            })}
        </nav>
    );
}
