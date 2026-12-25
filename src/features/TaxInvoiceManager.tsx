
import { ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import {
    useGetInvoiceStats,
    useGetSyncDays,
    useGetSyncInvoices,
    useResetSyncStatus,
} from "../hook/useSyncInvoices";
import type {
    IInvoiceRouteState,
    ISyncInvoiceFilters,
    ISyncConfig,
    ISyncInvoice,
    InvoiceStatus,
} from "../service/syncInvoicesService";
import { useTaxAccounts } from "../hook/useTaxAccounts";
import StatusBadge from "../components/StatusBadge";
import { useLocation, useParams } from "react-router-dom";
import AppWindow, { IWindowConfig } from "../components/AppWindow";
import { ComboPopup } from "../components/Select/ComboPopup";
import { InvoiceDateRange, isRangeReversed, type DateRange } from "./InvoiceDateRange";
import { formatAgo, formatNumber, getCurrentMonthDateRange } from "../lib/utils";
import { Braces, Cable, ChevronLeft, ChevronRight, CircleHelp, Clock, CodeXml, FileJson, List, Loader, MonitorDown, RefreshCcw, RotateCcw, Search, Trash2 } from "lucide-react";
import Button from "../components/Button";
import { formatDate } from "../api/services/tct.service";
import { dialog } from "../service/dialog.service";
import { Tabs } from "../components/Tabs";
import { showNotification } from "../lib/notification";
import clsx from "clsx";
import Input from "../components/Input";
import { SyncDaysErrorPopup } from "./SyncDaysErrorItem";
import { MaybeTooltip } from "../components/Tooltip/MaybeTooltip";
import { TaxAccountItem } from "./TaxAccountItem";
import { ITaxAccount } from "../service/taxAccountService";
import { Tooltip } from "../components/Tooltip/Tooltip";
import { emit } from "@tauri-apps/api/event";
import { InvoiceDataViewer } from "./InvoiceDataViewer";
import { mapInvoiceStatus, mapInvoiceStyle, mapInvoiceType, mapStatus, mapStatusLabel } from "./invoiceLabels";


const PAGE_SIZE = 100;

const INVOICE_TYPES = [
    { id: 1, label: "Hóa đơn mua vào" },
    { id: 2, label: "Hóa đơn bán ra" },
    { id: 3, label: "Mua vào MTT" },
    { id: 4, label: "Bán ra MTT" },
];


const DETAIL_STATUSES: { id: InvoiceStatus; label: string }[] = [
    { id: "pending", label: "Chờ lấy" },
    { id: "running", label: "Đang lấy" },
    { id: "completed", label: "Đã lấy" },
    { id: "failed", label: "Lỗi lấy" },
];

const UPLOAD_STATUSES: { id: InvoiceStatus; label: string }[] = [
    { id: "pending", label: "Chờ đồng bộ" },
    { id: "running", label: "Đang đồng bộ" },
    { id: "completed", label: "Đã đồng bộ" },
    { id: "failed", label: "Lỗi đồng bộ" },
];
const dateMonth = getCurrentMonthDateRange();
const initialFilters: ISyncInvoiceFilters = {
    tax_code: "",
    nbmst: undefined,
    khhdon: undefined,
    shdon: undefined,
    invoice_type: undefined,
    from_date: dateMonth.fromDate,
    to_date: dateMonth.toDate,
    detail_status: undefined,
    upload_status: undefined,
};
const initialSync: ISyncConfig = {
    taxCode: "",
    fromDate: dateMonth.toDate,
    toDate: dateMonth.toDate,
    taxSync: true,
    appSync: false,
    deleteData: false,
};

function Stat({ label, value, alert }: { label: string; value: ReactNode; alert?: boolean }) {
    return (
        <div className="min-w-0 flex-1 px-3 py-1.5">
            <div className="truncate text-xs text-muted-foreground">{label}</div>
            <div className={clsx("truncate text-base font-semibold tabular-nums", alert && "text-warning")}>{value}</div>
        </div>
    );
}

function FilterField({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 flex-col gap-1">
            <span className="truncate text-xs text-muted-foreground">{label}</span>
            {children}
        </div>
    );
}

function FilterSelect<T extends string | number>({ value, options, onChange }: {
    value?: T;
    options: { id: T; label: string }[];
    onChange: (value?: T) => void;
}) {
    return (
        <ComboPopup
            value={options.find((option) => option.id === value)}
            data={options}
            className={clsx("h-7 w-full", value !== undefined && "border-primary/40! bg-primary-soft")}
            onClear={() => onChange(undefined)}
            onSelect={(option) => onChange(option.id)}
            renderItem={(option) => (
                <div className={clsx("truncate px-2", !option && "text-muted-foreground")}>{option?.label ?? "Tất cả"}</div>
            )}
        />
    );
}

function SyncOption({ title, description, help, checked, disabled, danger, onChange }: {
    title: string;
    description: string;
    help: ReactNode;
    checked: boolean;
    disabled?: boolean;
    danger?: boolean;
    onChange: (checked: boolean) => void;
}) {
    return (
        <div
            className={clsx(
                "flex items-start gap-1 rounded-md border px-2.5 py-1.5 transition-colors",
                disabled ? "border-border opacity-50"
                    : !checked ? "border-border hover:bg-muted"
                        : danger ? "border-warning/50 bg-warning-soft"
                            : "border-success/40 bg-success-soft",
            )}
        >
            <label className={clsx("flex min-w-0 flex-1 items-start gap-2", disabled ? "cursor-not-allowed" : "cursor-pointer")}>
                <input
                    type="checkbox"
                    checked={checked}
                    disabled={disabled}
                    onChange={(e) => onChange(e.target.checked)}
                    className={clsx("mt-0.5 size-3.5 shrink-0", danger ? "accent-(--color-warning)" : "accent-(--color-success)")}
                />
                <span className="min-w-0">
                    <span className={clsx("block font-medium", danger && checked && "text-warning")}>{title}</span>
                    <span className="block text-xs text-muted-foreground">{description}</span>
                </span>
            </label>
            <Tooltip content={help}>
                <CircleHelp size={14} className="cursor-help text-muted-foreground" />
            </Tooltip>
        </div>
    );
}

export function TaxInvoiceManager() {

    const { taxCode } = useParams<{ taxCode: string }>();
    const routeState = useLocation().state as IInvoiceRouteState | null;

    const [taxCodeSelect, setTaxCodeSelect] = useState(taxCode);

    const {
        accounts,
        loadAccounts
    } = useTaxAccounts();

    const [search, setSearch] = useState("");

    const filteredAccounts = useMemo(() => {
        const keyword = search.trim().toLowerCase();

        return accounts.filter((item) => {
            const matchesKeyword = [
                item.tax_code,
                item.username,
                item.user_app ?? "",
                item.org_unit ?? "",
            ].some((value) => value.toLowerCase().includes(keyword));

            return matchesKeyword;
        });
    }, [accounts, search]);

    // Mở từ thanh điều hướng thì chưa chọn mã số thuế: lấy tài khoản đầu tiên.
    useEffect(() => {
        if (!taxCodeSelect && accounts.length > 0) setTaxCodeSelect(accounts[0].tax_code);
    }, [taxCodeSelect, accounts]);

    const account = useMemo(() => accounts.find(acc => acc.tax_code === taxCodeSelect), [taxCodeSelect, accounts]);

    const [page, setPage] = useState(1);
    const [localError, setLocalError] = useState<string | null>(null);

    const [filters, setFilters] = useState<ISyncInvoiceFilters>({
        ...(routeState?.filters ?? initialFilters),
        tax_code: taxCodeSelect,
    });

    const {
        data: stats,
        isLoading: statsLoading,
        refetch: getStats,
    } = useGetInvoiceStats(taxCodeSelect ?? "");

    // Tổng hợp số liệu thống kê một lần cho mỗi lần stats thay đổi
    const statCounts = useMemo(() => {
        const counts = { pending: 0, detailFailed: 0, uploadFailed: 0 };
        for (const item of stats?.groups ?? []) {
            if (item.detail_status === "pending") counts.pending += item.count;
            if (item.detail_status === "failed") counts.detailFailed += item.count;
            if (item.upload_status === "failed") counts.uploadFailed += item.count;
        }
        return counts;
    }, [stats]);

    const {
        data: syncDays = [],
        isLoading: syncDaysLoading,
        refetch: getSyncDays,
    } = useGetSyncDays(taxCodeSelect ?? "", false);

    const filterPage = useMemo(() => {
        return {
            ...filters,
            tax_code: taxCodeSelect,
        }
    }, [filters, taxCodeSelect]);

    const {
        data: invoicePage,
        isLoading: invoicesLoading,
        refetch: getInvoices,
    } = useGetSyncInvoices({
        taxCode: taxCodeSelect ?? "",
        filters: filterPage,
        page,
        page_size: PAGE_SIZE,
    });

    const { mutate: resetSyncStatus, isPending } = useResetSyncStatus();

    const [syncConfig, setSyncConfig] = useState({
        ...initialSync,
        taxCode: taxCodeSelect ?? ""
    });

    const updateFilter = <K extends keyof ISyncInvoiceFilters>(
        key: K,
        value: ISyncInvoiceFilters[K],
    ) => {
        setFilters((current) => ({
            ...current,
            [key]: value,
        }));
        // Đổi bộ lọc thì quay về trang đầu
        setPage(1);
    };

    const dateRange: DateRange = { from: filters.from_date, to: filters.to_date };
    const updateDateRange = ({ from, to }: DateRange) => {
        setFilters((current) => ({ ...current, from_date: from, to_date: to }));
        setPage(1);
    };

    // Số điều kiện đang lọc, không tính khoảng ngày
    const activeFilterCount = [
        filters.invoice_type,
        filters.detail_status,
        filters.upload_status,
        filters.nbmst,
        filters.khhdon,
        filters.shdon,
    ].filter((value) => value !== undefined).length;

    const clearFilters = () => {
        setFilters((current) => ({
            ...initialFilters,
            from_date: current.from_date,
            to_date: current.to_date,
        }));
        setPage(1);
    };

    const updateSyncConfig = <K extends keyof ISyncConfig>(
        key: K,
        value: ISyncConfig[K],
    ) => {
        setSyncConfig((current) => ({
            ...current,
            [key]: value,
        }));
    };

    // Chỉ thực hiện những lựa chọn đang dùng được: tài khoản không tự đồng bộ thì khóa
    // hai lựa chọn sau, và backend bỏ qua việc đẩy lại nếu đồng thời xóa dữ liệu.
    const canSyncApp = !!account?.auto_sync;
    const deleteData = canSyncApp && syncConfig.deleteData;
    const appSync = canSyncApp && syncConfig.appSync && !deleteData;
    const hasSyncAction = syncConfig.taxSync || appSync || deleteData;
    const appName = account?.type_app || "ứng dụng";
    const needAutoSync = "Tài khoản đang tắt tự đồng bộ";

    const onRefreshAll = async () => {
        void getStats();
        void getSyncDays();
        void getInvoices();
    }

    const handleReset = async () => {
        if (!filters.from_date || !filters.to_date) {
            showNotification({
                type: "warning",
                message: "Bạn phải nhập đủ ngày!"
            });
            return;
        };
        if (filters.from_date > filters.to_date) {
            showNotification({
                type: "warning",
                message: `Từ ngày ${formatDate(filters.from_date)} không được sau đến ngày ${formatDate(filters.to_date)}!`
            });
            return;
        };
        if (!hasSyncAction) {
            showNotification({
                type: "warning",
                message: "Bạn phải chọn ít nhất 1 chức năng!"
            });
            return;
        };
        const actions = [
            {
                enabled: syncConfig.taxSync,
                text: (
                    <>
                        Quét lại dữ liệu từ{" "}
                        <span className="font-bold text-red-700">cơ quan thuế</span>
                        {" "}để lấy bổ sung dữ liệu còn thiếu và cập nhật thông tin hóa đơn.
                    </>
                ),
            },
            {
                enabled: appSync,
                text: (
                    <>
                        Đồng bộ lại toàn bộ hóa đơn trong khoảng thời gian này sang ứng dụng{" "}
                        <span className="font-bold text-red-700">{account?.type_app}</span>.
                    </>
                ),
            },
            {
                enabled: deleteData,
                text: (
                    <>
                        <span className="font-bold text-red-700">Xóa dữ liệu</span> hóa đơn đã tải về trong khoảng thời gian này nhằm giảm dung lượng lưu trữ.
                    </>
                ),
            },
        ];

        const enabledActions = actions.filter(item => item.enabled);

        const confirmed = await dialog.question(
            `Mã số thuế: ${taxCodeSelect} muốn trong khoảng thời gian này thực hiện?`,
            `Từ ngày: ${formatDate(filters.from_date)} đến ngày ${formatDate(filters.to_date)}`,
            {
                confirmText: "Xác nhận"
            },
            <div className="mt-2 rounded-sm border border-gray-300 px-2.5 py-2 text-xs">
                <div className="space-y-1 italic leading-relaxed">
                    {enabledActions.map((item, index) => (
                        <div key={index}>
                            <span>{index + 1}. </span>
                            {item.text}
                        </div>
                    ))}
                </div>
            </div>

        );
        if (!confirmed) return;
        resetSyncStatus({
            taxSync: syncConfig.taxSync,
            appSync,
            deleteData,
            taxCode: taxCodeSelect ?? "",
            fromDate: filters.from_date,
            toDate: filters.to_date,
        },
            {
                onSuccess: () => {
                    onRefreshAll();
                    showNotification({ type: "success", message: "Cập nhật thành công" });
                },
                onError: (error) => {
                    console.error("Reset sync status failed:", error);
                    showNotification({ type: "error", message: "Không thể cập nhật" })
                },
            },
        );
    };

    const onViewData = useCallback((invoice: ISyncInvoice) => {
        dialog.open({
            type: "info",
            message: ``,
            title: ["Hóa đơn", invoice.khhdon, invoice.shdon != null && `số ${invoice.shdon}`].filter(Boolean).join(" "),
            content: <InvoiceDataViewer invoice={invoice} />,
            size: "5xl",
            closeIcon: true,
            hideIcon: true
        });
    }, [])

    const totalPages = invoicePage?.total_pages ?? 0;
    const invoiceItems = invoicePage?.items ?? [];

    const handleSelect = useCallback((account: ITaxAccount) => {
        if (account.tax_code === taxCodeSelect) return;
        setTaxCodeSelect(account.tax_code);
        setPage(1);
    }, [taxCodeSelect])

    useEffect(() => {
        if (localError) dialog.info(
            localError,
            "Thông tin lỗi",
        );
    }, [localError]);
    const [tab, setTab] = useState(0);

    const beforeClose = async () => {
        // await emit('modal_closed');
    }
    const config: IWindowConfig = useMemo(() => { return { name: "historyInvoice", show: true } }, [])

    const contentHelp = useMemo((): Record<'taxSync' | 'appSync' | 'deleteData', ReactNode> => {
        return {
            taxSync: (
                <div className="space-y-2 p-1">
                    <div className="font-bold">
                        Lấy lại dữ liệu thiếu từ cơ quan thuế
                    </div>
                    <div className="rounded-sm border border-yellow-700/50 bg-yellow-950/40 px-2.5 py-2 text-xs text-yellow-100">
                        <div className="italic leading-relaxed text-yellow-100/90">
                            Hệ thống sẽ kết nối đến cơ quan thuế để lấy bổ sung các dữ liệu hóa đơn còn thiếu, bao gồm thông tin chi tiết và dữ liệu XML (nếu chưa có). Sau khi hoàn thiện dữ liệu, hệ thống sẽ tự động cập nhật lại hóa đơn sang ứng dụng {account?.type_app}.

                            <br /><br />

                            Quá trình này có thể mất nhiều thời gian tùy thuộc vào số lượng hóa đơn và tốc độ phản hồi từ cơ quan thuế.
                        </div>
                    </div>
                </div>
            ),
            appSync: (
                <div className="space-y-2 p-1">
                    <div className="font-bold">
                        Đồng bộ lại dữ liệu sang ứng dụng
                    </div>
                    <div className="rounded-sm border border-yellow-700/50 bg-yellow-950/40 px-2.5 py-2 text-xs text-yellow-100">
                        <div className="italic leading-relaxed text-yellow-100/90">
                            Hệ thống sẽ sử dụng dữ liệu hóa đơn hiện có trong kho lưu trữ để cập nhật lại sang ứng dụng {account?.type_app}.

                            <br /><br />

                            Chức năng này không lấy lại dữ liệu từ cơ quan thuế. Nếu hóa đơn đang thiếu thông tin chi tiết hoặc dữ liệu XML, quá trình cập nhật có thể tiếp tục thất bại.
                        </div>
                    </div>
                </div>
            ),
            deleteData: (
                <div className="space-y-2 p-1">
                    <div className="font-bold">
                        Xóa dữ liệu hóa đơn lưu trữ
                    </div>
                    <div className="rounded-sm border border-red-700/50 bg-red-950/40 px-2.5 py-2 text-xs text-red-100">
                        <div className="italic leading-relaxed text-red-100/90">
                            Hệ thống sẽ xóa dữ liệu hóa đơn đang lưu trữ trên máy tính nhằm giải phóng dung lượng ổ cứng.

                            <br /><br />

                            <strong>Lưu ý:</strong> Dữ liệu đã xóa sẽ không được tự động lấy lại từ cơ quan thuế hoặc cập nhật lại sang ứng dụng {account?.type_app}. Vui lòng kiểm tra kỹ trước khi thực hiện.
                        </div>
                    </div>
                </div>
            )
        };
    }, [account?.type_app])

    return (
        <AppWindow
            config={config}
            content={
                <div data-tauri-drag-region className="flex min-w-0 flex-1 items-center gap-2">
                    <ComboPopup
                        value={filteredAccounts.find(i => i.tax_code === taxCodeSelect)}
                        data={filteredAccounts}
                        onSelect={(item) => {
                            setTaxCodeSelect(item.tax_code);
                            setPage(1);
                        }}
                        addToolbar={
                            <div className="w-full flex gap-2 items-center">
                                <span className="flex-1 font-medium text-sm">Danh sách tài khoản:</span>
                                <div className="w-40">
                                    <Input autoFocus classInput="rounded-full" icon={<Search size={15} />} value={search} onChange={(e) => setSearch(e.target.value)} />
                                </div>
                            </div>
                        }
                        hiddenArrow={true}
                        haveBorder={false}
                        filedId="tax_code"
                        backdrop={true}
                        className="w-6"
                        renderDisplay={(item) => <Tooltip title="Danh sách tài khoản"><Button iconOnly={true} variant="ghost" icon={<List size={15} />} /></Tooltip>}
                        renderItem={(account, _isSelected, index) => <TaxAccountItem index={index} account={account} handleSelect={handleSelect} />}
                    />
                    <div data-tauri-drag-region className="min-w-0 flex-1 truncate text-sm font-semibold">
                        <span data-tauri-drag-region className="text-primary">{taxCodeSelect}</span>
                        {account?.note && ` · ${account.note}`}
                    </div>

                    <Button
                        variant="ghost"
                        className="h-6"
                        icon={<RefreshCcw size={13} />}
                        onClick={() => onRefreshAll()}
                        disabled={statsLoading || invoicesLoading}
                    >
                        Làm mới
                    </Button>
                </div>
            }
            callBack={{ beforeClose }}
        >
            <div className="flex h-full min-h-0 w-full min-w-0 flex-col gap-2 text-sm text-foreground p-2 bg-background">
                <div className="flex shrink-0 flex-col gap-2">
                    <div className="flex divide-x divide-border rounded-lg border border-border bg-white">
                        <Stat label="Tổng hóa đơn" value={formatNumber(stats?.total ?? 0)} />
                        <Stat label="Chờ lấy chi tiết" value={formatNumber(statCounts.pending)} />
                        <Stat label="Lỗi lấy chi tiết" value={formatNumber(statCounts.detailFailed)} alert={statCounts.detailFailed > 0} />
                        <Stat label="Lỗi đẩy dữ liệu" value={formatNumber(statCounts.uploadFailed)} alert={statCounts.uploadFailed > 0} />
                        <Stat label="Đồng bộ từ ngày" value={formatDate(account?.start_date) || "–"} />
                        <Stat label="Quét gần nhất" value={account?.updated_at ? formatAgo(account.updated_at) : "Chưa quét"} />
                    </div>
                    <section className="rounded-lg border border-border bg-white px-2 pb-2">
                        <Tabs variant="line" defaultActiveTab={tab} onChange={(idx) => setTab(idx)}>
                            <Tabs.Header>
                                <Tabs.Tab index={0} labelClassActive="font-semibold">{"Bộ lọc hóa đơn"}</Tabs.Tab>
                                <Tabs.Tab index={1} labelClassActive="font-semibold">
                                    Cập nhật đồng bộ
                                </Tabs.Tab>
                            </Tabs.Header>
                            <Tabs.Content className="border-0">
                                <Tabs.Panel index={0} className="border-0 px-1! pt-2!">
                                    <div className="space-y-2">
                                        <InvoiceDateRange
                                            value={dateRange}
                                            onChange={updateDateRange}
                                            action={activeFilterCount > 0 && (
                                                <Button variant="ghost" icon={<RotateCcw size={13} />} onClick={clearFilters}>
                                                    Xóa lọc ({activeFilterCount})
                                                </Button>
                                            )}
                                        />
                                        <div className="grid grid-cols-6 gap-2">
                                            <FilterField label="Loại hóa đơn">
                                                <FilterSelect
                                                    value={filters.invoice_type}
                                                    options={INVOICE_TYPES}
                                                    onChange={(value) => updateFilter("invoice_type", value)}
                                                />
                                            </FilterField>
                                            <FilterField label="Dữ liệu">
                                                <FilterSelect
                                                    value={filters.detail_status}
                                                    options={DETAIL_STATUSES}
                                                    onChange={(value) => updateFilter("detail_status", value)}
                                                />
                                            </FilterField>
                                            <FilterField label="Đồng bộ">
                                                <FilterSelect
                                                    value={filters.upload_status}
                                                    options={UPLOAD_STATUSES}
                                                    onChange={(value) => updateFilter("upload_status", value)}
                                                />
                                            </FilterField>
                                            <FilterField label="MST bán/mua">
                                                <Input
                                                    aria-label="MST bán/mua"
                                                    placeholder="Nhập đủ MST"
                                                    classInput="px-2"
                                                    value={filters.nbmst ?? ""}
                                                    onChange={(e) => updateFilter("nbmst", e.target.value || undefined)}
                                                />
                                            </FilterField>
                                            <FilterField label="Ký hiệu">
                                                <Input
                                                    aria-label="Ký hiệu"
                                                    placeholder="Nhập đủ ký hiệu"
                                                    classInput="px-2"
                                                    value={filters.khhdon ?? ""}
                                                    onChange={(e) => updateFilter("khhdon", e.target.value || undefined)}
                                                />
                                            </FilterField>
                                            <FilterField label="Số hóa đơn">
                                                <Input
                                                    aria-label="Số hóa đơn"
                                                    inputMode="numeric"
                                                    placeholder="Nhập đủ số"
                                                    classInput="px-2"
                                                    value={filters.shdon ?? ""}
                                                    onChange={(e) => updateFilter("shdon", Number(e.target.value.replace(/\D/g, "")) || undefined)}
                                                />
                                            </FilterField>
                                        </div>
                                    </div>
                                </Tabs.Panel>
                                <Tabs.Panel index={1} className="border-0 px-1! pt-2!">
                                    <div className="space-y-2">
                                        <InvoiceDateRange
                                            value={dateRange}
                                            onChange={updateDateRange}
                                            action={
                                                <Button
                                                    onClick={handleReset}
                                                    loading={isPending}
                                                    disabled={!hasSyncAction || !filters.from_date || !filters.to_date || isRangeReversed(dateRange)}
                                                    icon={deleteData && !syncConfig.taxSync ? <Trash2 size={14} /> : <MonitorDown size={14} />}
                                                >
                                                    {deleteData && !syncConfig.taxSync ? "Xóa dữ liệu" : "Đồng bộ lại"}
                                                </Button>
                                            }
                                        />
                                        <div className="grid grid-cols-3 gap-2">
                                            <SyncOption
                                                title="Lấy lại từ cơ quan thuế"
                                                description="Quét lại để bổ sung dữ liệu còn thiếu"
                                                help={contentHelp.taxSync}
                                                checked={syncConfig.taxSync}
                                                onChange={(value) => updateSyncConfig("taxSync", value)}
                                            />
                                            <SyncOption
                                                title={`Đẩy lại sang ${appName}`}
                                                description={!canSyncApp ? needAutoSync
                                                    : deleteData ? "Không dùng cùng xóa dữ liệu"
                                                        : "Dùng dữ liệu đã lưu trên máy"}
                                                help={contentHelp.appSync}
                                                checked={appSync}
                                                disabled={!canSyncApp || deleteData}
                                                onChange={(value) => updateSyncConfig("appSync", value)}
                                            />
                                            <SyncOption
                                                danger
                                                title="Xóa dữ liệu đã lưu"
                                                description={canSyncApp ? "Giảm dung lượng lưu trên máy" : needAutoSync}
                                                help={contentHelp.deleteData}
                                                checked={deleteData}
                                                disabled={!canSyncApp}
                                                onChange={(value) => updateSyncConfig("deleteData", value)}
                                            />
                                        </div>
                                    </div>
                                </Tabs.Panel>
                            </Tabs.Content>
                        </Tabs>
                    </section>
                </div>
                {/* Main content: 1/3 sync days + 2/3 invoices */}
                <div className="flex-1 grid min-h-0 grid-cols-1">
                    <section className="min-w-0 min-h-0 flex flex-col overflow-hidden rounded-lg border border-border bg-white">
                        {/* Header: giữ nguyên chiều cao */}
                        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-1.5">
                            <h3 className="flex-1 font-semibold">Danh sách hóa đơn</h3>
                            <div className="flex gap-1 items-center">
                                <SyncDaysErrorPopup days={syncDays} loading={syncDaysLoading} />
                            </div>
                            <span className="inline-flex items-center gap-1.5 rounded-full border border-blue-100 bg-blue-50 px-2.5 py-1 text-xs font-medium text-blue-700">
                                <span className="text-sm font-bold tabular-nums">
                                    {(invoicePage?.total ?? 0).toLocaleString("vi-VN")}
                                </span>
                                hóa đơn
                            </span>
                        </div>

                        {/* Chỉ chiếm phần không gian còn lại */}
                        <div className="flex-1 min-h-0 overflow-auto">

                            <div className="min-w-full w-max">
                                <table className="w-full min-w-max border-collapse text-left">
                                    <thead className="bg-gray-100">
                                        <tr>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-14 px-2 py-1 font-medium">#</th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-30 px-2 py-1 font-medium">
                                                {[1, 3].includes(filters.invoice_type ?? 0)
                                                    ? "MST người bán"
                                                    : [2, 4].includes(filters.invoice_type ?? 0)
                                                        ? "MST người mua"
                                                        : "MST bán/mua"}
                                            </th>

                                            <th className="sticky top-0 z-10 bg-gray-100 w-25 px-2 py-1 font-medium">
                                                Phân loại
                                            </th>

                                            <th className="sticky top-0 z-10 bg-gray-100 w-20 px-2 py-1 font-medium">
                                                Ký hiệu
                                            </th>

                                            <th className="sticky top-0 z-10 bg-gray-100 w-25 px-2 py-1 font-medium text-right">
                                                Số HĐ
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-28 px-2 py-1 font-medium text-center">
                                                Ngày lập
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 px-2 py-1 font-medium">
                                                {[1, 3].includes(filters.invoice_type ?? 0)
                                                    ? "Tên người bán"
                                                    : [2, 4].includes(filters.invoice_type ?? 0)
                                                        ? "Tên người mua"
                                                        : "Tên người bán/mua"}
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-18 px-2 py-1 font-medium">
                                                Tiền tệ
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-32 px-2 py-1 font-medium text-right">
                                                Tiền hàng
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-25 px-2 py-1 font-medium text-right">
                                                Thuế
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-32 px-2 py-1 font-medium text-right">
                                                Tổng tiền
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-35 px-2 py-1 font-medium">
                                                Dữ liệu
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-35 px-2 py-1 font-medium">
                                                Đồng bộ
                                            </th>
                                            <th className="sticky top-0 z-10 bg-gray-100 w-50 px-2 py-1 font-medium">
                                                Trạng thái
                                            </th>
                                            <th className="sticky top-0 right-0 z-30 w-20 px-2 py-1 font-medium text-center bg-gray-100">
                                                Xem
                                            </th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {invoiceItems.length === 0 ? (
                                            <tr>
                                                <td colSpan={15} className="py-10 text-center">
                                                    <div className="flex flex-col items-center justify-center gap-2 text-gray-400">
                                                        <FileJson size={22} />
                                                        <span className="text-sm font-medium">
                                                            Không có dữ liệu hóa đơn
                                                        </span>
                                                        <span className="text-xs">
                                                            Vui lòng thay đổi điều kiện tìm kiếm.
                                                        </span>
                                                    </div>
                                                </td>
                                            </tr>
                                        ) : (invoiceItems.map((invoice, index) => (
                                            <tr
                                                key={`${invoice.tax_code}-${invoice.invoice_type}-${invoice.invoice_key}`}
                                                className="border-t border-gray-100 hover:bg-gray-50"
                                            >
                                                <td className="whitespace-nowrap px-2 py-1">
                                                    {index + 1 + (PAGE_SIZE * (page - 1))}
                                                </td>

                                                <td className="whitespace-nowrap px-2 py-1">
                                                    {invoice.nbnmmst}
                                                </td>

                                                <td className="whitespace-nowrap px-2 py-1">
                                                    {mapInvoiceType[invoice.invoice_type]}
                                                </td>

                                                <td className="whitespace-nowrap px-2 py-1 text-green-700">
                                                    {invoice.khhdon ?? "—"}
                                                </td>

                                                <td className="whitespace-nowrap px-2 py-1 text-right text-blue-700">
                                                    {invoice.shdon ?? "—"}
                                                </td>
                                                <td className="whitespace-nowrap px-2 py-1 text-center">
                                                    {formatDate(invoice.invoice_date)}
                                                </td>
                                                <td className="whitespace-nowrap px-2 py-1">
                                                    {invoice.nbnmten}
                                                </td>

                                                <td className="whitespace-nowrap px-2 py-1">
                                                    {invoice.dvtte ?? "—"}
                                                </td>
                                                <td className="whitespace-nowrap px-2 py-1 text-right">
                                                    {formatNumber(invoice.tgtcthue, (invoice.tgia ?? 1) !== 1 ? 2 : 0)}
                                                </td>
                                                <td className="whitespace-nowrap px-2 py-1 text-right">
                                                    {formatNumber(invoice.tgtthue, (invoice.tgia ?? 1) !== 1 ? 2 : 0)}
                                                </td>
                                                <td className="whitespace-nowrap px-2 py-1 text-right">
                                                    {formatNumber(invoice.tgtttbso, (invoice.tgia ?? 1) !== 1 ? 2 : 0)}
                                                </td>
                                                <td className="px-2 py-1">
                                                    <MaybeTooltip enabled={!!invoice.detail_error} tooltip={invoice.detail_error!}>
                                                        <StatusBadge
                                                            type={mapStatus[invoice.detail_status]}
                                                            label={mapStatusLabel[invoice.detail_status]}
                                                        />
                                                    </MaybeTooltip>
                                                </td>

                                                <td className="px-2 py-1">
                                                    <MaybeTooltip enabled={!!invoice.upload_error} tooltip={invoice.upload_error!}>
                                                        <StatusBadge
                                                            type={mapStatus[invoice.upload_status]}
                                                            label={mapStatusLabel[invoice.upload_status]}
                                                        />
                                                    </MaybeTooltip>
                                                </td>
                                                <td className="px-2 py-1">
                                                    <StatusBadge
                                                        variant="text"
                                                        type={mapInvoiceStyle[invoice.tthai as any]}
                                                        label={mapInvoiceStatus[invoice.tthai as any]}
                                                    />
                                                </td>
                                                <td className="px-2 py-1 sticky right-0 z-20 bg-white">
                                                    <Tooltip title="Xem dữ liệu" subTitle="(Hóa đơn, JSON, XML)">
                                                        <div
                                                            className="flex gap-1 justify-center cursor-pointer"
                                                            onClick={() => onViewData(invoice)}
                                                        >
                                                            <CodeXml size={15} className="text-blue-500" />
                                                            <Braces size={15} className="text-red-500" />
                                                        </div>
                                                    </Tooltip>
                                                </td>
                                            </tr>
                                        )))}
                                    </tbody>
                                </table>
                            </div>
                        </div>

                        {/* Pagination */}
                        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border px-3 py-1">
                            <span className="text-xs text-gray-500">
                                Trang {invoicePage?.page ?? page}
                                {totalPages > 0 ? ` / ${totalPages}` : ""}
                                {" · "}
                                {PAGE_SIZE} dòng/trang
                            </span>

                            <div className="flex gap-2">
                                <Button
                                    iconOnly={true}
                                    variant="ghost"
                                    icon={<ChevronLeft size={15} />}
                                    disabled={
                                        invoicesLoading ||
                                        page <= 1
                                    }
                                    onClick={() => setPage((prevPage) => Math.max(prevPage - 1, 1))}
                                />
                                <Button
                                    iconOnly={true}
                                    variant="ghost"
                                    icon={<ChevronRight size={15} />}
                                    disabled={
                                        invoicesLoading ||
                                        totalPages === 0 ||
                                        page >= totalPages
                                    }
                                    onClick={() => setPage((prevPage) => Math.min(prevPage + 1, totalPages))}
                                />
                            </div>
                        </div>
                    </section>
                </div>
            </div>
        </AppWindow>
    );
}
