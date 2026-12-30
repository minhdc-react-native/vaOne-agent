import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { Link, MonitorSmartphone, RefreshCw, TriangleAlert } from "lucide-react";
import AppWindow, { IWindowConfig } from "../components/AppWindow";
import Button from "../components/Button";
import { ComboPopup } from "../components/Select/ComboPopup";
import StatusBadge, { type StatusType } from "../components/StatusBadge";
import { AllowedOrigins } from "../features/AllowedOrigins";
import { UnsyncedInvoices } from "../features/UnsyncedInvoices";
import { useWebAppsChanged } from "../hook/useWebAppsChanged";
import { formatAgo, formatNumber } from "../lib/utils";
import { webAppErrorText, webAppService, type IWebApp } from "../service/webAppService";

const appKey = (app: IWebApp) => `${app.taxCode}|${app.storeCode.trim().toLowerCase()}`;

function syncMode({ stats, error }: IWebApp): { type: StatusType; label: string } {
    if (error || !stats) return { type: "danger", label: "Không đọc được số liệu" };
    if (!stats.found) return { type: "warning", label: "Chưa khai báo mã số thuế" };
    if (!stats.autoSync) return { type: "draft", label: "Đồng bộ thủ công" };
    if (stats.webCanSync) return { type: "warning", label: "Tự động đồng bộ đang tạm dừng" };
    return stats.autoSyncHere
        ? { type: "success", label: "Tự động đồng bộ" }
        : { type: "progress", label: `Tự động sang nơi khác (${stats.typeApp})` };
}

function WebAppItem({ app }: { app: IWebApp }) {
    const mode = syncMode(app);
    return (
        <div className="flex min-w-0 items-center gap-3 px-2 py-1">
            <MonitorSmartphone size={17} className="shrink-0 text-primary" />
            <span className="min-w-0 flex-1">
                <span className="block truncate font-semibold">
                    {[app.storeCode || "vaShop", app.name].filter(Boolean).join(" · ")}
                </span>
                <span className="block truncate text-xs text-muted-foreground">
                    {[
                        `MST ${app.taxCode}`,
                        app.origin.replace(/^https?:\/\//, ""),
                        `Kết nối ${formatAgo(app.connectedAt)}`,
                        app.tabs > 1 && `${app.tabs} tab`,
                    ].filter(Boolean).join(" · ")}
                </span>
            </span>
            {app.stats?.found && (
                <span className="shrink-0 text-right tabular-nums">
                    <span className="block font-semibold">{formatNumber(app.stats.unsynced)}</span>
                    <span className="block text-xs text-muted-foreground">chưa đồng bộ</span>
                </span>
            )}
            <StatusBadge type={mode.type} label={mode.label} className="shrink-0" />
        </div>
    );
}

export default function WebApps() {
    const navigate = useNavigate();
    const config: IWindowConfig = useMemo(() => ({ name: "webApps" }), []);
    const { data, error, isPending, isFetching, refetch } = useQuery({
        queryKey: ["web-apps"],
        queryFn: webAppService.list,
        staleTime: 0,
        refetchInterval: 30_000,
    });

    const allowed = useQuery({
        queryKey: ["web-origins"],
        queryFn: webAppService.allowedOrigins,
        staleTime: 0,
    });
    const [showAllowed, setShowAllowed] = useState(false);
    const connected = useMemo(() => new Set((data ?? []).map((app) => app.origin)), [data]);

    useWebAppsChanged(refetch);

    const apps = useMemo(() => (data ?? []).map((app) => ({ ...app, key: appKey(app) })), [data]);
    const [syncing, setSyncing] = useState(false);
    const [selectedKey, setSelectedKey] = useState("");
    // Chưa chọn, hoặc kết nối đang chọn đã đóng: lấy kết nối đầu tiên.
    const selected = apps.find((app) => app.key === selectedKey) ?? apps[0];

    return (
        <AppWindow
            title="Web app đã kết nối"
            config={config}
            content={
                <>
                    <Button
                        variant={showAllowed ? "secondary" : "ghost"}
                        className="h-6 px-2"
                        icon={<Link size={13} />}
                        aria-expanded={showAllowed}
                        onClick={() => setShowAllowed(!showAllowed)}
                    >
                        Link được phép{allowed.data && ` (${allowed.data.length})`}
                    </Button>
                    <Button
                        variant="ghost"
                        className="h-6 px-2"
                        icon={<RefreshCw size={13} className={clsx(isFetching && "animate-spin")} />}
                        onClick={() => {
                            refetch();
                            allowed.refetch();
                        }}
                    >
                        Làm mới
                    </Button>
                </>
            }
        >
            <div className="flex h-full w-full min-w-0 flex-col gap-2 bg-background p-2 text-sm">
                {showAllowed && (allowed.error ? (
                    <p className="shrink-0 rounded-lg border border-border bg-white p-3 text-warning">
                        Không đọc được link được phép: {webAppErrorText(allowed.error)}
                    </p>
                ) : (
                    <AllowedOrigins origins={allowed.data ?? []} connected={connected} onChanged={allowed.refetch} />
                ))}
                {error ? (
                    <div className="flex items-center gap-2 rounded-lg border border-border bg-white p-3 text-warning">
                        <TriangleAlert size={15} className="shrink-0" />
                        <span className="min-w-0 flex-1">Không đọc được danh sách: {webAppErrorText(error)}</span>
                    </div>
                ) : isPending ? (
                    <p className="p-6 text-center text-muted-foreground">Đang tải...</p>
                ) : !selected ? (
                    <div className="flex flex-col items-center gap-2 rounded-lg border border-border bg-white px-6 py-14 text-center">
                        <MonitorSmartphone size={24} className="text-muted-foreground" />
                        <div className="text-base font-semibold">Chưa có web app nào kết nối</div>
                        <p className="max-w-md text-muted-foreground">
                            Mở vaShop bằng trình duyệt trên máy này và đăng nhập cửa hàng đã khai báo mã số thuế. Web sẽ tự kết nối.
                        </p>
                    </div>
                ) : (
                    <>
                        <ComboPopup
                            value={selected}
                            data={apps}
                            filedId="key"
                            placement="bottom-start"
                            backdrop
                            disabled={syncing}
                            // Đổi kết nối sẽ dừng lượt đồng bộ nên khóa lại khi đang chạy.
                            onClick={async (_, toggle) => { if (!syncing) toggle(); }}
                            className={clsx("shrink-0 bg-white", syncing && "pointer-events-none opacity-60")}
                            onSelect={(app) => setSelectedKey(app.key)}
                            renderDisplay={() => <WebAppItem app={selected} />}
                            renderItem={(app) => app && <WebAppItem app={app} />}
                        />
                        {selected.stats?.found ? (
                            <UnsyncedInvoices key={selected.key} app={selected} onRunningChange={setSyncing} />
                        ) : (
                            <div className="flex flex-col items-center gap-2 rounded-lg border border-border bg-white px-6 py-10 text-center">
                                <p className="text-muted-foreground">
                                    {selected.error
                                        ? `Không đọc được số liệu: ${selected.error}`
                                        : `Mã số thuế ${selected.taxCode} chưa được khai báo nên chưa có hóa đơn để đồng bộ.`}
                                </p>
                                {!selected.error && <Button onClick={() => navigate("/tax-config")}>Khai báo tài khoản</Button>}
                            </div>
                        )}
                    </>
                )}
            </div>
        </AppWindow>
    );
}
