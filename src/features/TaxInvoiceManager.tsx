
import { ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import {
    useGetInvoiceStats,
    useGetSyncDays,
    useGetSyncInvoices,
    useResetSyncStatus,
} from "../hook/useSyncInvoices";
import type {
    ISyncInvoiceFilters,
    ISyncConfig,
    ISyncInvoice,
} from "../service/syncInvoicesService";
import { useTaxAccounts } from "../hook/useTaxAccounts";
import StatusBadge, { StatusType } from "../components/StatusBadge";
import { useNavigate, useParams } from "react-router-dom";
import AppWindow, { IWindowConfig } from "../components/AppWindow";
import { ComboPopup } from "../components/Select/ComboPopup";
import { DateInput } from "../components/Date/DateInput";
import { formatNumber, getCurrentMonthDateRange } from "../lib/utils";
import { Braces, Cable, ChevronLeft, ChevronRight, Clock, CodeXml, FileJson, List, Loader, MonitorDown, RefreshCcw, Search } from "lucide-react";
import Button from "../components/Button";
import { formatDate } from "../api/services/tct.service";
import { dialog } from "../service/dialog.service";
import { Tabs } from "../components/Tabs";
import Switch from "../components/Switch";
import { showNotification } from "../lib/notification";
import clsx from "clsx";
import Input from "../components/Input";
import { SyncDaysError } from "./SyncDaysErrorItem";
import { MaybeTooltip } from "../components/Tooltip/MaybeTooltip";
import { TaxAccountItem } from "./TaxAccountItem";
import { ITaxAccount } from "../service/taxAccountService";
import { Tooltip } from "../components/Tooltip/Tooltip";
import { Line } from "../components/Line";
import { emit } from "@tauri-apps/api/event";
import { InvoiceDataViewer } from "./InvoiceDataViewer";


const PAGE_SIZE = 100;

const INVOICE_TYPES = [
    { id: 1, label: "Hóa đơn mua vào" },
    { id: 2, label: "Hóa đơn bán ra" },
    { id: 3, label: "Mua vào MTT" },
    { id: 4, label: "Bán ra MTT" },
];
const mapInvoiceType: Record<number, string> = {
    1: "Mua vào",
    2: "Bán ra",
    3: "Mua vào MTT",
    4: "Bán ra MTT"
}

const mapInvoiceStatus: Record<number, string> = {
    1: "Hóa đơn mới",
    2: "Hóa đơn thay thế",
    3: "Hóa đơn điều chỉnh",
    4: "Hóa đơn đã bị thay thế",
    5: "Hóa đơn đã bị điều chỉnh"
}
const mapInvoiceStyle: Record<number, StatusType> = {
    1: "pending",
    2: "warning",
    3: "progress",
    4: "draft",
    5: "draft"
}

const mapStatus: Record<string, StatusType> = {
    pending: "pending",
    running: "continue",
    completed: "success",
    failed: "danger"
}
const DETAIL_STATUSES = [
    { id: "pending", label: "Chờ lấy" },
    { id: "running", label: "Đang lấy" },
    { id: "completed", label: "Đã lấy" },
    { id: "failed", label: "Lỗi lấy" },
];

const UPLOAD_STATUSES = [
    { id: "pending", label: "Chờ đồng bộ" },
    { id: "running", label: "Đang đồng bộ" },
    { id: "completed", label: "Đã đồng bộ" },
    { id: "failed", label: "Lỗi đồng bộ" },
];
const mapStatusLabel: Record<string, string> = {
    pending: "Chờ thực hiện",
    running: "Đang thực hiện",
    completed: "Hoàn thành",
    failed: "Lỗi"
}
const dateMonth = getCurrentMonthDateRange();
const initialFilters: ISyncInvoiceFilters = {
    tax_code: "",
    nbmst: undefined,
    khhdon: undefined,
    shdon: undefined,
    invoice_type: undefined,
    from_date: dateMonth.toDate,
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

function StatCard({
    label,
    value,
    classNumber
}: {
    label: string;
    value: number;
    classNumber?: string;
}) {
    return (
        <div className="w-full rounded-xl border border-gray-200 bg-white py-1 px-2">
            <div className="truncate text-sm text-gray-500">{label}</div>
            <div className={clsx("mt-1 text-lg font-semibold tabular-nums text-right", classNumber)}>
                {value.toLocaleString("vi-VN")}
            </div>
        </div>
    );
}

export function TaxInvoiceManager() {

    const { taxCode } = useParams<{ taxCode: string }>();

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

    const account = useMemo(() => accounts.find(acc => acc.tax_code === taxCodeSelect), [taxCodeSelect, accounts]);

    const [page, setPage] = useState(1);
    const [localError, setLocalError] = useState<string | null>(null);

    const [filters, setFilters] = useState<ISyncInvoiceFilters>({
        ...initialFilters,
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

    const updateSyncConfig = <K extends keyof ISyncConfig>(
        key: K,
        value: ISyncConfig[K],
    ) => {
        setSyncConfig((current) => ({
            ...current,
            [key]: value,
        }));
    };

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
                message: `Đến ngày ${formatDate(filters.to_date)} phải nhỏ hơn từ ngày ${formatDate(filters.from_date)}!`
            });
            return;
        };
        if (!syncConfig.taxSync && (!account?.auto_sync || (!syncConfig.appSync && !syncConfig.deleteData))) {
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
                enabled: account?.auto_sync && syncConfig.appSync,
                text: (
                    <>
                        Đồng bộ lại toàn bộ hóa đơn trong khoảng thời gian này sang ứng dụng{" "}
                        <span className="font-bold text-red-700">{account?.type_app}</span>.
                    </>
                ),
            },
            {
                enabled: syncConfig.deleteData,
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
            ...syncConfig,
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
            title: `Hóa đơn: ${invoice.shdon}`,
            text: {
                confirmText: "Thoát"
            },
            content: <InvoiceDataViewer invoice={invoice} />,
            size: "4xl"
        });
    }, [])

    const totalPages = invoicePage?.total_pages ?? 0;
    const invoiceItems = invoicePage?.items ?? [];

    const [fullScreen, setFullScreen] = useState(false);
    const navigate = useNavigate();

    const onClose = useCallback(() => {
        navigate(`/tax-config/${taxCodeSelect}`);
    }, [taxCodeSelect])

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
    const config: IWindowConfig = useMemo(() => { return { name: "historyInvoice", show: true, fullScreen } }, [fullScreen])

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
            fullScreen={fullScreen}
            setFullScreen={setFullScreen}
            content={
                <div data-tauri-drag-region className="cursor-pointer flex-1 flex flex-wrap items-center justify-between gap-3">
                    <ComboPopup
                        value={filteredAccounts.find(i => i.tax_code === taxCodeSelect)}
                        data={filteredAccounts}
                        onSelect={(item) => {
                            setTaxCodeSelect(item.tax_code)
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
                    <div data-tauri-drag-region className="flex-1 mt-1 text-sm font-semibold">
                        <span data-tauri-drag-region className="text-red-600">{taxCodeSelect}</span>
                        {" - "}{account?.note}
                    </div>

                    <Button
                        variant="ghost"
                        className="h-6"
                        icon={<RefreshCcw size={18} className="text-gray-500" />}
                        onClick={() => onRefreshAll()}
                        disabled={statsLoading || invoicesLoading}
                    >
                        Làm mới dữ liệu
                    </Button>
                </div>
            }
            callBack={{ beforeClose, onClose }}
        >
            <div className="flex h-full min-h-0 w-full min-w-0 flex-col gap-4 text-sm text-gray-800 p-2 bg-gray-100">
                <div className="flex gap-1">
                    <div className="flex flex-col gap-1 w-70 shrink-0">
                        <div className="flex gap-1 h-14 rounded-xl border border-gray-200 bg-white px-3 py-2">
                            <Clock className="h-10 w-10 shrink-0 text-gray-400" />
                            <div className="flex-1 space-y-1 text-xs">
                                <div className="text-sm flex gap-1 justify-between text-gray-500">
                                    <span>Ngày bắt đầu: </span>
                                    <span className="text-gray-800">{formatDate(account?.start_date)}</span>
                                </div>
                                <Line />
                                <div className="w-full flex gap-1 justify-between">
                                    <Cable size={15} className="text-red-700" />
                                    <span className="font-bold text-gray-800">
                                        {account?.updated_at
                                            ? formatDate(account.updated_at, true)
                                            : "Chưa đồng bộ"}
                                    </span>
                                </div>
                            </div>
                        </div>
                        <div className="grid grid-cols-2 gap-1 flex-1">
                            <StatCard
                                label="Tổng hóa đơn"
                                value={stats?.total ?? 0}
                                classNumber="text-green-600"
                            />

                            <StatCard
                                label="Chờ lấy chi tiết"
                                value={statCounts.pending}
                                classNumber="text-blue-600"
                            />

                            <StatCard
                                label="Lỗi lấy chi tiết"
                                value={statCounts.detailFailed}
                                classNumber="text-orange-600"
                            />

                            <StatCard
                                label="Lỗi upload"
                                value={statCounts.uploadFailed}
                                classNumber="text-orange-600"
                            />
                        </div>
                    </div>
                    <section className="flex-1 rounded border border-gray-200 bg-white p-3 space-y-1">
                        <Tabs variant="line" defaultActiveTab={tab} onChange={(idx) => setTab(idx)}>
                            <Tabs.Header>
                                <Tabs.Tab index={0} labelClassActive="font-semibold">{"Bộ lọc hóa đơn"}</Tabs.Tab>
                                <Tabs.Tab index={1} labelClassActive="font-semibold">
                                    Cập nhật đồng bộ
                                </Tabs.Tab>
                            </Tabs.Header>
                            <Tabs.Content className="border-0">
                                <Tabs.Panel index={0} className="border border-gray-300 rounded-md">
                                    {/* Filters */}
                                    <div className="flex-1 bg-white p-3 space-y-1 h-28 w-100">
                                        <div className="flex gap-1 flex-1">
                                            <div className="flex-1 flex gap-1 items-center">
                                                <span className="w-12 shrink-0">Loại</span>
                                                <ComboPopup
                                                    value={INVOICE_TYPES.find(i => i.id === filters.invoice_type)}
                                                    data={INVOICE_TYPES}
                                                    className="w-45 shrink-0 h-7"
                                                    onClear={() => {
                                                        updateFilter(
                                                            "invoice_type",
                                                            undefined,
                                                        );
                                                    }}
                                                    onSelect={(item: any) => {
                                                        updateFilter(
                                                            "invoice_type",
                                                            item.id,
                                                        )
                                                    }}
                                                    renderItem={(item) => <div key={item?.id} className="text-sm px-2 w-40 shrink-0">{item?.label}</div>}
                                                />
                                            </div>
                                            <div className="w-57.5 shrink-0">
                                                <DateInput
                                                    label="Từ ngày"
                                                    labelWidth={100}
                                                    labelPosition="left"
                                                    value={filters.from_date ?? ""}
                                                    onChange={(value) =>
                                                        updateFilter(
                                                            "from_date",
                                                            value || undefined,
                                                        )
                                                    }
                                                />
                                            </div>
                                            <div className="w-55 shrink-0">
                                                <DateInput
                                                    label="Đến ngày"
                                                    labelWidth={130}
                                                    labelPosition="left"
                                                    value={filters.to_date ?? ""}
                                                    onChange={(value) =>
                                                        updateFilter(
                                                            "to_date",
                                                            value || undefined,
                                                        )
                                                    }
                                                />
                                            </div>
                                        </div>
                                        <div className="flex gap-1">
                                            <div className="flex-1 flex gap-1 items-center">
                                                <span className="w-12 shrink-0">Dữ liệu</span>
                                                <ComboPopup
                                                    value={DETAIL_STATUSES.find(i => i.id === filters.detail_status)}
                                                    data={DETAIL_STATUSES}
                                                    className="w-45 shrink-0 h-7"
                                                    onClear={() => {
                                                        updateFilter(
                                                            "detail_status",
                                                            undefined,
                                                        );
                                                    }}
                                                    onSelect={(item: any) => {
                                                        updateFilter(
                                                            "detail_status",
                                                            item.id,
                                                        )
                                                    }}
                                                    renderItem={(item) => <div key={item?.id} className="text-sm px-2 w-40 shrink-0">{item?.label}</div>}
                                                />
                                            </div>

                                            <div className="flex-2 flex gap-1 items-center">
                                                <span className="w-17.5 shrink-0">Đồng bộ</span>
                                                <ComboPopup
                                                    value={UPLOAD_STATUSES.find(i => i.id === filters.upload_status)}
                                                    data={UPLOAD_STATUSES}
                                                    className="w-39 shrink-0 h-7"
                                                    onClear={() => {
                                                        updateFilter(
                                                            "upload_status",
                                                            undefined,
                                                        );
                                                    }}
                                                    onSelect={(item: any) => {
                                                        updateFilter(
                                                            "upload_status",
                                                            item.id,
                                                        )
                                                    }}
                                                    renderItem={(item) => <div key={item?.id} className="text-sm px-2 w-40 shrink-0">{item?.label}</div>}
                                                />
                                            </div>
                                        </div>
                                        <div className="flex gap-1 flex-1">
                                            <div className="flex-1 w-58 shrink-0">
                                                <Input
                                                    label="MST"
                                                    autoFocus
                                                    labelPosition="left"
                                                    labelWidth={53}
                                                    value={filters.nbmst ?? ""}
                                                    onChange={(e) =>
                                                        updateFilter(
                                                            "nbmst",
                                                            e.target.value || undefined,
                                                        )
                                                    }
                                                />
                                            </div>
                                            <div className="w-57.5 shrink-0">
                                                <Input
                                                    label="Ký hiệu"
                                                    labelPosition="left"
                                                    labelWidth={98}
                                                    value={filters.khhdon ?? ""}
                                                    onChange={(e) =>
                                                        updateFilter(
                                                            "khhdon",
                                                            e.target.value || undefined,
                                                        )
                                                    }
                                                />
                                            </div>
                                            <div className="w-55 shrink-0">
                                                <Input
                                                    label="Số hóa đơn"
                                                    type="number"
                                                    labelPosition="left"
                                                    className="text-right"
                                                    value={filters.shdon ?? ""}
                                                    onChange={(e) =>
                                                        updateFilter(
                                                            "shdon",
                                                            Number(e.target.value) || undefined,
                                                        )
                                                    }
                                                />
                                            </div>
                                        </div>
                                    </div>
                                </Tabs.Panel>
                                <Tabs.Panel index={1} className="border border-gray-300 rounded-md">
                                    <div className="flex gap-2 h-full">
                                        <div className="flex-1 bg-white p-3 space-y-2 h-28 w-100">
                                            <div className="flex gap-1 flex-1">
                                                <div className="flex-1 w-50">
                                                    <DateInput
                                                        label="Từ ngày"
                                                        labelPosition="left"
                                                        required
                                                        value={filters.from_date ?? ""}
                                                        onChange={(value) =>
                                                            updateFilter(
                                                                "from_date",
                                                                value || undefined,
                                                            )
                                                        }
                                                    />
                                                </div>
                                                <div className="w-50">
                                                    <DateInput
                                                        label="Đến ngày"
                                                        labelPosition="left"
                                                        required
                                                        value={filters.to_date ?? ""}
                                                        onChange={(value) =>
                                                            updateFilter(
                                                                "to_date",
                                                                value || undefined,
                                                            )
                                                        }
                                                    />
                                                </div>
                                                <div className="flex-1" />
                                            </div>
                                            <div className="flex gap-4 items-center">
                                                <div className="flex flex-col gap-1">
                                                    <Switch
                                                        label="Lấy lại dữ liệu thiếu từ cơ quan thuế"
                                                        contentHelp={contentHelp.taxSync}
                                                        checked={syncConfig.taxSync}
                                                        onChange={(value) =>
                                                            updateSyncConfig("taxSync", value)
                                                        }
                                                    />
                                                    {account?.auto_sync && <Switch
                                                        label="Đồng bộ lại dữ liệu sang ứng dụng"
                                                        contentHelp={contentHelp.appSync}
                                                        checked={syncConfig.appSync}
                                                        onChange={(value) =>
                                                            updateSyncConfig("appSync", value)
                                                        }
                                                    />}
                                                    {account?.auto_sync && <Switch
                                                        label="Xóa dữ liệu hóa đơn lưu trữ"
                                                        contentHelp={contentHelp.deleteData}
                                                        checked={syncConfig.deleteData}
                                                        onChange={(value) =>
                                                            updateSyncConfig("deleteData", value)
                                                        }
                                                    />}
                                                </div>
                                            </div>
                                        </div>
                                        <div className="h-full p-4">
                                            <Button className="h-full" onClick={handleReset} icon={isPending ? <Loader className="animate-spin" /> : <MonitorDown className="text-gray-500" />} variant="ghost">
                                                Đồng bộ lại
                                            </Button>
                                        </div>
                                    </div>
                                </Tabs.Panel>
                            </Tabs.Content>
                        </Tabs>
                    </section>
                </div>
                {/* Main content: 1/3 sync days + 2/3 invoices */}
                <div className="flex-1 grid min-h-0 grid-cols-1 gap-4">
                    <section className="min-w-0 min-h-0 flex flex-col overflow-hidden rounded border border-gray-200 bg-white xl:col-span-2">
                        {/* Header: giữ nguyên chiều cao */}
                        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-gray-200 px-3 py-3">
                            <h3 className="flex-1 font-semibold">Danh sách hóa đơn</h3>
                            <div className="flex gap-1 items-center">
                                <ComboPopup
                                    data={syncDays}
                                    renderDisplay={(item) => <div className="px-2">{`Lỗi đồng bộ theo ngày:`}<span className="ml-2 text-sm font-semibold text-red-500">{syncDays.length}</span></div>}
                                    renderItem={(item) => <SyncDaysError key={item?.id} item={item} />}
                                />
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
                                                <td colSpan={14} className="py-10 text-center">
                                                    <div className="flex flex-col items-center justify-center gap-2 text-gray-400">
                                                        <i className="ki-duotone ki-file-deleted text-3xl">
                                                            <span className="path1" />
                                                            <span className="path2" />
                                                        </i>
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
                                                className="border-t border-gray-100 hover:bg-gray-50 font-xs"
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
                        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-gray-200 px-3 py-3">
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
