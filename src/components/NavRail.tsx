import { useQuery } from "@tanstack/react-query";
import { useLocation, useNavigate } from "react-router-dom";
import clsx from "clsx";
import { Building2, FileText, LayoutDashboard, MonitorSmartphone, RefreshCw, Settings, type LucideIcon } from "lucide-react";
import { useSupplierSession, type ISupplierSession } from "../hook/useSupplierSyncs";
import { useWebAppsChanged } from "../hook/useWebAppsChanged";
import { webAppService, type INavCounts } from "../service/webAppService";

const ITEMS: { route: string; label: string; icon: LucideIcon; count?: keyof INavCounts; countLabel?: string }[] = [
    { route: "/dashboard", label: "Tổng quan", icon: LayoutDashboard },
    { route: "/tax-config", label: "Tài khoản", icon: Building2, count: "accounts", countLabel: "tài khoản" },
    { route: "/history-invoice", label: "Hóa đơn", icon: FileText },
    { route: "/web-apps", label: "Web app", icon: MonitorSmartphone, count: "webApps", countLabel: "đang kết nối" },
    { route: "/supplier-sync", label: "Đồng bộ", icon: RefreshCw },
    { route: "/settings", label: "Cài đặt", icon: Settings },
];

/** Phần biểu tượng của logo; chữ kèm theo quá nhỏ để đọc ở cỡ này. */
const M_INVOICE_ICON = { width: 22, backgroundImage: "url(/m-invoice.png)", backgroundSize: "53px auto", backgroundPosition: "-15px -2px" };
const PROVIDER_ICONS: Record<ISupplierSession["source"], React.CSSProperties> = {
    "M-SMI": M_INVOICE_ICON,
    "M-INVOICE": M_INVOICE_ICON,
    "SAVE-INVOICE": { width: 17, backgroundImage: "url(/save-invoice.png)", backgroundSize: "auto 22px", backgroundPosition: "0 0" },
};

/** Mục Đồng bộ khi đang đăng nhập: logo và mã nhà cung cấp, chấm xanh là đang có phiên. */
const ProviderItem = ({ source }: ISupplierSession) => (
    <>
        <span className="relative -mt-[5px]">
            <span className="block h-[22px] bg-no-repeat" style={PROVIDER_ICONS[source]} />
            <span className="absolute -right-1 -bottom-0.5 h-2.5 w-2.5 rounded-full bg-emerald-500 ring-2 ring-white" />
        </span>
        <span className={clsx(source.length > 9 && "text-[10px] leading-4 tracking-tight")}>{source}</span>
    </>
);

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
    const session = useSupplierSession();

    return (
        <nav aria-label="Điều hướng" className="flex w-21 shrink-0 flex-col gap-1 border-r border-border bg-white p-1.5">
            {ITEMS.map(({ route, label, icon: Icon, count, countLabel }) => {
                const active = pathname.startsWith(route);
                const value = count && counts?.[count];
                const provider = route === "/supplier-sync" ? session : null;
                const hint = provider ? `${label}: đang đăng nhập ${provider.source}, tài khoản ${provider.username}` : undefined;
                return (
                    <button
                        key={route}
                        type="button"
                        title={hint}
                        aria-label={hint}
                        aria-current={active ? "page" : undefined}
                        onClick={() => !active && navigate(route)}
                        className={clsx(
                            "flex cursor-pointer flex-col items-center gap-1 rounded-md py-2 text-xs font-medium whitespace-nowrap",
                            "outline-none focus-visible:ring-2 focus-visible:ring-primary/40",
                            active ? "bg-primary-soft text-primary" : "text-muted-foreground hover:bg-muted hover:text-foreground",
                        )}
                    >
                        {provider ? <ProviderItem {...provider} /> : <>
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
                        </>}
                    </button>
                );
            })}
        </nav>
    );
}
