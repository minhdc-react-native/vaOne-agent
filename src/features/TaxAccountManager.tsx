
import { ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
    Building2,
    CalendarSearch,
    Check,
    FileDown,
    History,
    KeyRound,
    List,
    Loader,
    MessageCircleMore,
    MessageCircleWarning,
    Plus,
    RotateCw,
    Save,
    Trash2,
} from "lucide-react";
import Input from "../components/Input";
import { BorderLabel } from "../components/BorderLabel";
import { DateInput } from "../components/Date/DateInput";
import Switch from "../components/Switch";
import Button from "../components/Button";
import { dialog } from "../service/dialog.service";
import { useCheckLoginApp, useCheckTaxAccountLogin, useTaxAccounts } from "../hook/useTaxAccounts";
import { ITaxAccount, ITaxAccountInput, TypeApp } from "../service/taxAccountService";
import { Loading } from "../components/Loading";
import InvoiceTypeCheckbox from "./InvoiceTypeCheckbox";
import { Tooltip } from "../components/Tooltip/Tooltip";
import { showNotification } from "../lib/notification";
import { data, useNavigate, useParams } from "react-router-dom";
import { useVirtualized } from "../hook/useVirtualized";
import { formatDate } from "../api/services/tct.service";
import { useLatest } from "../hook/useLatest";
import { usePauseTaxSyncWorker } from "../hook/usePauseTaxSyncWorker";
import { formatAgo, isEmpty } from "../lib/utils";
import StatusBadge, { type StatusType } from "../components/StatusBadge";
import { ComboPopup } from "../components/Select/ComboPopup";
import { BusinessInfo } from "./BusinessInfo";
import { KEY_TAX_ACCOUNT_SCROLL_TOP } from "../pages/TaxConfig";
import { useAppStore } from "../stores/app.store";
import { invoke } from "@tauri-apps/api/core";
import { createChromeLauncher } from "../service/chromeLauncher";
// Chiều cao cố định, phải khớp với style của từng dòng (cuộn ảo dựa vào số này).
const ROW_HEIGHT = 88;
type AuthStatus = "pending" | "authenticated" | "failed";

const createEmptyAccount = (): ITaxAccount => ({
    tax_code: "",
    username: "",
    password_key: "",
    start_date: new Date().toLocaleDateString("sv-SE"),
    enabled: true,
    invoice_type: "[1,2,3,4]",
    auto_sync: false,
    access_code: "",
    type_app: "vaOne",
    user_app: "",
    pass_app_key: "",
    org_unit: "",

    auth_status: "pending",

    last_login_at: null,
    last_auth_error: null,

    last_sync_at: null,
    last_sync_status: "pending",
    last_sync_error: null,

    created_at: null,
    updated_at: null,

    note: null,
    url_api: null,
    auth_fail_count: 0,
    auth_blocked: false,
    app_auth_status: "",
    app_auth_fail_count: 0,
    app_auth_blocked: false,
    last_app_login_at: null,
    last_app_auth_error: null
});
const authLabels: Record<AuthStatus, string> = {
    pending: "Chưa xác thực",
    authenticated: "Đã xác thực",
    failed: "Xác thực lỗi",
};

function Field({
    label,
    required,
    children,
}: {
    label: string;
    required?: boolean;
    children: React.ReactNode;
}) {
    return (
        <div className="group relative min-w-0">
            <BorderLabel required={required}>{label}</BorderLabel>
            {children}
        </div>
    );
}

const AUTH_TYPES: Record<AuthStatus, StatusType> = {
    pending: "inactive",
    authenticated: "success",
    failed: "warning",
};

/** Ứng dụng đích cho phép chọn. "vaOnline" tạm ẩn: thêm lại vào đây khi mở lại. */
const TARGET_APPS: TypeApp[] = ["vaOne", "vaShop"];

const INVOICE_TYPE_NAMES: Record<number, string> = { 1: "Mua vào", 2: "Bán ra", 3: "Mua vào MTT", 4: "Bán ra MTT" };

function invoiceTypesText(value: string) {
    try {
        const types: number[] = JSON.parse(value);
        if (types.length === 4) return "Tất cả loại hóa đơn";
        return types.map((t) => INVOICE_TYPE_NAMES[t]).filter(Boolean).join(", ") || "Chưa chọn loại hóa đơn";
    } catch {
        return "Chưa chọn loại hóa đơn";
    }
}

/** Công tắc trên thẻ tài khoản; khi đang lưu thì hiện biểu tượng xoay đúng vị trí công tắc. */
function AccountToggle({ label, loading, checked, onChange }: {
    label: string;
    loading: boolean;
    checked: boolean;
    onChange: (checked: boolean) => void;
}) {
    if (loading) return (
        <div className="flex items-center gap-1.5 text-xs font-medium">
            {label}
            <span className="grid w-[19px] place-items-center"><Loader className="animate-spin" size={12} /></span>
        </div>
    );
    return <Switch className="gap-1.5" label={label} labelClass="text-xs whitespace-nowrap" checked={checked} onChange={onChange} />;
}

interface ITaxAccountManager {
    isRunning: boolean;
}
export default function TaxAccountManager({ isRunning }: ITaxAccountManager) {

    const { taxCode } = useParams<{ taxCode: string | undefined }>();
    const {
        accounts,
        saving,
        error,
        createAccount,
        updateAccount,
        updateAutoSync,
        deleteAccount,
    } = useTaxAccounts();

    const [loading, setLoading] = useState(false);

    const { mutateAsync: checkLogin, isPending: isCheckingLogin } = useCheckTaxAccountLogin();

    const { mutateAsync: checkLoginApp, isPending: isCheckingLoginApp } = useCheckLoginApp();

    const [form, setForm] = useState<ITaxAccount>(createEmptyAccount);
    const [selectedTaxCode, setSelectedTaxCode] = useState<string | null>(taxCode ?? null);
    const [search, setSearch] = useState("");
    const [isError, setIsError] = useState(false);
    const [isEdit, setIsEdit] = useState(false);
    const [localError, setLocalError] = useState("");

    const filteredAccounts = useMemo(() => {
        const keyword = search.trim().toLowerCase();

        return accounts.filter((item) => {
            const matchesKeyword = [
                item.tax_code,
                item.username,
                item.user_app ?? "",
                item.org_unit ?? "",
            ].some((value) => value.toLowerCase().includes(keyword));

            const matchesError =
                !isError ||
                item.auth_blocked ||
                item.app_auth_blocked;

            return matchesKeyword && matchesError;
        });
    }, [accounts, search, isError]);

    const updateField = <K extends keyof ITaxAccount>(
        key: K,
        value: ITaxAccount[K],
    ) => {
        setForm((prev) => ({ ...prev, [key]: value }));
        setLocalError("");
    };

    const refSecretKeys = useRef<{
        taxPasswordKey: string;
        appPasswordKey: string | null;
    } | null>(null);
    const refInput = useRef<HTMLInputElement>(null);
    const handleNew = () => {
        setForm(createEmptyAccount());
        setSelectedTaxCode(null);
        refSecretKeys.current = null;
        setIsEdit(false);
        setLocalError("");
        requestAnimationFrame(() => refInput.current?.focus());

    };
    const refSelect = useRef<ITaxAccount>(null);
    const [currentIndex, setCurrentIndex] = useState(-1)
    const handleSelect = (account?: ITaxAccount) => {
        if (!account) {
            handleNew();
            return;
        }
        const newForm: ITaxAccount = {
            ...account,
            password_key: "",
            pass_app_key: "",
        };
        refSelect.current = newForm;
        setForm(newForm);
        refSecretKeys.current = {
            taxPasswordKey: account.password_key,
            appPasswordKey: account.pass_app_key,
        };

        setSelectedTaxCode(account.tax_code);
        setCurrentIndex(filteredAccounts.findIndex(a => a.tax_code === account.tax_code));
        setIsEdit(true);
        setLocalError("");
    };

    const refTaxCode = useLatest(selectedTaxCode);
    const scrolledToParam = useRef(false);
    useEffect(() => {
        // Chưa tải xong danh sách: giữ nguyên mã số thuế lấy từ URL.
        if (accounts.length === 0) return;
        if (taxCode && !scrolledToParam.current) {
            scrolledToParam.current = true;
            const index = filteredAccounts.findIndex(acc => acc.tax_code === taxCode);
            if (index > 0) containerRef.current?.scrollTo({ top: (index - 1) * ROW_HEIGHT });
        }
        const accountSelected = filteredAccounts.find(acc => acc.tax_code === refTaxCode.current) ?? filteredAccounts[0];
        handleSelect(accountSelected);
    }, [filteredAccounts])

    useEffect(() => {
        const displayError = localError || error;
        if (displayError) dialog.info(
            displayError,
            "Thông tin lỗi",
        );
    }, [localError, error]);
    const [orgUnits, setOrgUnits] = useState<{ id: string, value: string, tax_code: string }[]>([]);

    useEffect(() => {
        setOrgUnits([]);
        // if (form.auto_sync && refSelect.current) {
        //     handleCheckLoginApp(refSelect.current);
        //     refSelect.current = null;
        // } else {
        //     setOrgUnits([]);
        // }
    }, [
        form.tax_code,
        form.access_code
    ])

    const handleCheckLoginApp = async (newForm?: ITaxAccount) => {
        const _form = newForm || form;
        const password = refSecretKeys.current?.appPasswordKey || _form.pass_app_key;
        if (isEmpty(_form.access_code) || isEmpty(_form.user_app) || isEmpty(password)) {
            showNotification({
                type: "warning",
                message: "Bạn cần nhập đủ thông tin đăng nhập"
            });
            return;
        }
        const taxCode = _form.tax_code.trim();
        const isVaOne = _form.type_app === "vaOne";
        if (isVaOne && !taxCode) {
            showNotification({
                type: "warning",
                message: "Bạn cần nhập mã số thuế ở thông tin tài khoản để lấy đơn vị"
            });
            return;
        }
        const nextAccount: ITaxAccount = {
            ..._form,
            tax_code: taxCode,
            username: taxCode,
        };
        const checkData = {
            account: {
                ...nextAccount,
                password_key: refSecretKeys.current?.taxPasswordKey ?? "",
                pass_app_key: refSecretKeys.current?.appPasswordKey ?? null
            },
            passwords: {
                taxPassword: _form.password_key,
                appPassword: _form.pass_app_key
            },
        };
        setLocalError("");
        try {
            const response = await checkLoginApp(checkData);
            const allUnits: typeof orgUnits = response.org_units || [];
            // vaOne: chỉ lấy đơn vị trùng mã số thuế của tài khoản, không theo tenant (access_code).
            const units = isVaOne
                ? allUnits.filter(unit => unit.tax_code?.trim() === taxCode)
                : allUnits;
            setOrgUnits(units);
            if (isVaOne && units.length === 0) {
                showNotification({
                    type: "warning",
                    message: `Không có đơn vị nào có mã số thuế ${taxCode}`
                });
            }
            // Đơn vị đang chọn không còn trong danh sách đã lọc thì phải chọn lại.
            const invalidUnit = isVaOne && !units.some(unit => unit.id === _form.org_unit);
            if (isEmpty(_form.org_unit) || invalidUnit) updateField("org_unit", units.length > 0 ? units[0].id : "");
        } catch (error) {
            setLocalError(
                error instanceof Error ? error.message : String(error),
            );
        }
    }
    const [loadingUpdate, setLoadingUpdate] = useState<{ taxCode: string, field: "enabled" | "autoSync" } | null>(null);

    const handleSaveAutoSync = async (fieldChange: 'enabled' | 'autoSync',
        taxCode: string, enabled: boolean,
        autoSync: boolean, accessCode?: string) => {
        if (isRunning) {
            showNotification({
                type: "warning",
                message: "Bạn phải dừng dịch vụ đồng bộ mới được cập nhật!"
            })
            return;
        }
        if (isEmpty(accessCode) && autoSync && fieldChange === "autoSync") {
            showNotification({
                type: "warning",
                message: "Dữ liệu không đủ thông tin để bật cơ chế dồng bộ tự động!"
            })
            return
        };
        setLocalError("");
        try {
            setLoadingUpdate({ taxCode, field: fieldChange });
            await updateAutoSync(taxCode, enabled, autoSync);
        } catch (error) {
            setLocalError(
                error instanceof Error ? error.message : String(error),
            );
        } finally {
            setLoadingUpdate(null);
        }
    }

    const handleSave = async () => {
        if (isRunning && isEdit) {
            showNotification({
                type: "warning",
                message: "Bạn phải dừng dịch vụ đồng bộ mới được cập nhật!"
            })
            return;
        }
        setLocalError("");
        const taxCode = form.tax_code.trim();

        if (!taxCode || !form.start_date) {
            setLocalError(
                "Vui lòng nhập mã số thuế và ngày bắt đầu.",
            );
            return;
        }

        if (!form.password_key.trim() && !isEdit) {
            setLocalError("Vui lòng nhập khóa tham chiếu mật khẩu thuế.");
            return;
        }

        // Tài khoản cũ lưu vaOnline: phải chuyển sang ứng dụng còn được hỗ trợ.
        if (!TARGET_APPS.includes(form.type_app)) {
            showNotification({
                type: "warning",
                message: `Vui lòng chọn Ứng dụng đích: ${TARGET_APPS.join(" hoặc ")}.`,
            });
            return;
        }

        if (
            form.auto_sync &&
            (
                !form.access_code?.trim() ||
                !form.user_app?.trim() ||
                !form.org_unit?.trim() || (!form.pass_app_key?.trim() && !isEdit)
            )
        ) {
            setLocalError(
                "Khi bật tự động đồng bộ, vui lòng nhập mã truy cập, " +
                "tài khoản ứng dụng và mã đơn vị.",
            );
            return;
        }

        const duplicate = accounts.some(
            (item) =>
                item.tax_code === taxCode &&
                item.tax_code !== selectedTaxCode,
        );

        if (duplicate) {
            setLocalError("Mã số thuế này đã tồn tại.");
            return;
        }

        const nextAccount: ITaxAccount = {
            ...form,
            tax_code: taxCode,
            username: taxCode,
        };

        // Nếu sửa và không nhập mật khẩu mới, giữ key cũ.
        // Nếu có mật khẩu mới, backend sẽ tạo/cập nhật key tương ứng.

        const input: ITaxAccountInput = {
            tax_code: nextAccount.tax_code,
            username: nextAccount.username,
            password_key: nextAccount.password_key,
            start_date: nextAccount.start_date,
            enabled: nextAccount.enabled,
            invoice_type: nextAccount.invoice_type,
            auto_sync: nextAccount.auto_sync,
            access_code: nextAccount.access_code,
            type_app: nextAccount.type_app,
            user_app: nextAccount.user_app,
            pass_app_key: nextAccount.pass_app_key,
            org_unit: nextAccount.org_unit,
            note: nextAccount.note,
            url_api: nextAccount.url_api,
        };

        try {
            setLoading(true);
            // Chỉ truyền mật khẩu thực sự mới nhập trên form.
            // Không truyền key tham chiếu vào passwords.
            const checkData = {
                account: {
                    ...nextAccount,
                    password_key: refSecretKeys.current?.taxPasswordKey ?? "",
                    pass_app_key: refSecretKeys.current?.appPasswordKey ?? null
                },
                passwords: {
                    taxPassword: form.password_key,
                    appPassword: form.pass_app_key
                },
            };

            const response = await checkLogin(checkData);
            input.note = response.name;

            setLocalError("");

            const savedAccount: ITaxAccount = (isEdit && selectedTaxCode) ? await updateAccount(selectedTaxCode, input) : await createAccount(input);

            // Cập nhật lại key tham chiếu từ dữ liệu đã lưu.
            refSecretKeys.current = {
                taxPasswordKey: savedAccount.password_key,
                appPasswordKey: savedAccount.pass_app_key,
            };

            setSelectedTaxCode(taxCode);

            // Không giữ mật khẩu plaintext trong form sau khi lưu.
            setForm({
                ...savedAccount,
                password_key: "",
                pass_app_key: "",
            });

            showNotification({
                type: "success",
                message: `${isEdit ? "Cập nhật thành công: " : "Thêm mới thành công: "}${taxCode}`
            });

            setIsEdit(true);
        } catch (error) {
            console.error("Lỗi lưu tài khoản:", error);
            setLocalError(
                error instanceof Error ? error.message : String(error),
            );
        } finally {
            setLoading(false);
        }
    };
    const navigate = useNavigate();

    const onHistoryInvoice = (taxCode: string) => {
        navigate(`/history-invoice/${encodeURIComponent(taxCode)}`);
    }

    // const setOpenOverlay = useAppStore(appStore => appStore.setOpenOverlay);
    // const onHistoryInvoice = async (taxCode: string) => {
    //     try {
    //         setOpenOverlay(true);
    //         await invoke("open_modal_window", { route: `/history-invoice/${taxCode}`, name: "historyInvoice" });
    //         setSelectedTaxCode(taxCode);
    //     } catch (error) {
    //         console.error("Không thể mở tiến trình đồng bộ:", error);
    //     }
    // };

    const handleDelete = async (taxCode: string) => {
        if (isRunning) {
            showNotification({
                type: "warning",
                message: "Bạn phải dừng dịch vụ đồng bộ mới được cập nhật!"
            })
            return;
        }
        if (saving) return;

        const confirmed = await dialog.question(
            `Bạn có chắc muốn xóa tài khoản ${taxCode}?`,
            "Xóa tài khoản",
        );

        if (!confirmed) return;
        try {
            await deleteAccount(taxCode);
            handleNew();
        } catch (error) {
            setLocalError(JSON.stringify(error));
        }
    };
    // Ưu tiên lỗi kiểm tra form, sau đó đến lỗi từ hook.


    const containerRef = useRef<HTMLDivElement>(null);

    const {
        visibleData,
        offsetTop,
        offsetBottom,
    } = useVirtualized({
        data: filteredAccounts,
        rowHeight: ROW_HEIGHT,
        containerRef,
    });

    const saveScrollPosition = () => {
        const container = containerRef.current;
        if (!container) return;

        sessionStorage.setItem(
            KEY_TAX_ACCOUNT_SCROLL_TOP,
            String(container.scrollTop)
        );
    };

    useLayoutEffect(() => {
        const container = containerRef.current;
        if (!container) return;

        const savedPosition = sessionStorage.getItem(
            KEY_TAX_ACCOUNT_SCROLL_TOP
        );

        if (savedPosition !== null) {
            container.scrollTop = Number(savedPosition);
        }
    }, []);

    const tooltipContentError = useCallback((error1: string | null, error2: string | null): ReactNode => {
        return (
            <div className="space-y-2 p-1">
                <div className="font-bold">
                    Thông tin lỗi
                </div>

                <div className="rounded-sm border border-yellow-700/50 bg-yellow-950/40 px-2.5 py-2 text-xs text-yellow-100">
                    <div className="mb-1 font-semibold text-yellow-300">
                        Chi tiết
                    </div>

                    <div className="italic leading-relaxed text-yellow-100/90">
                        {error1 && <i className="block">
                            {error2 ? '1.' : ''} {error1}
                        </i>}

                        {error2 && <i className="block">
                            {error1 ? '2.' : ''} {error2}
                        </i>}
                    </div>
                </div>
            </div>
        );
    }, [])

    const label_access_code = useMemo(() => {
        switch (form.type_app) {
            case "vaOnline":
                return "Domain truy cập";
            case "vaOne":
                return "Mã số thuế";
            case "vaShop":
                return "Mã cửa hàng"
            default:
                return "Mã truy cập";
        }
    }, [form.type_app]);

    return (
        <div className="flex h-full min-h-0 flex-col bg-background text-foreground p-2 w-full" >
            <div
                className="grid min-h-0 flex-1
                grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)] gap-2
                overflow-hidden"
            >
                {/* Danh sách */}
                <section className="flex min-h-0 flex-col overflow-hidden border border-border rounded-lg bg-white">
                    <div className="flex shrink-0 items-center justify-between
                        border-b border-border px-3 h-9 gap-2">
                        <div className="flex items-center gap-2 text-xs
                                font-semibold tracking-wide
                                text-muted-foreground">
                            <List size={14} />
                            {accounts.length} tài khoản
                        </div>

                        <div className="w-36">
                            <Input
                                placeholder="Tìm mã số thuế..."
                                autoFocus
                                sizeInput="xs"
                                value={search}
                                onChange={(e) => setSearch(e.target.value)}
                            />
                        </div>
                        <Switch
                            label="Chỉ xem lỗi"
                            labelClass="text-xs"
                            checked={isError}
                            onChange={(value) =>
                                setIsError(value)
                            }
                        />
                    </div>
                    <div className="min-h-0 flex-1 overflow-y-auto bg-background/60 p-1.5" ref={containerRef}>
                        {filteredAccounts.length === 0 ? (
                            <div className="flex h-full min-h-48 flex-col
                                items-center justify-center gap-3 text-center">
                                <div className="flex size-12 items-center
                                    justify-center rounded-full bg-muted">
                                    <Building2
                                        size={22}
                                        className="text-muted-foreground"
                                    />
                                </div>
                                <div>
                                    <p className="text-sm font-medium">
                                        {search
                                            ? "Không tìm thấy tài khoản"
                                            : "Chưa có tài khoản thuế"}
                                    </p>
                                    <p className="mt-1 text-xs text-muted-foreground">
                                        {search
                                            ? "Thử từ khóa tìm kiếm khác."
                                            : "Thêm tài khoản để bắt đầu cấu hình."}
                                    </p>
                                </div>
                                {!search && (
                                    <button
                                        type="button"
                                        onClick={handleNew}
                                        className="text-sm font-medium text-primary
                                            hover:underline hover:cursor-pointer"
                                    >
                                        + Thêm tài khoản đầu tiên
                                    </button>
                                )}
                            </div>
                        ) : (
                            <div>
                                <div style={{ height: offsetTop }} />
                                {visibleData.map((account) => {
                                    const selected = selectedTaxCode === account.tax_code;
                                    const updating = loadingUpdate?.taxCode === account.tax_code ? loadingUpdate.field : null;
                                    return (
                                        <div key={account.tax_code} style={{ height: ROW_HEIGHT }} className="pb-1.5">
                                            <div
                                                onClick={() => handleSelect(account)}
                                                className={`flex h-full cursor-pointer flex-col rounded-lg border px-3 pt-2 pb-1 transition-colors
                                                    ${selected
                                                        ? "border-primary/50 bg-primary-soft"
                                                        : "border-border bg-white hover:border-gray-300 hover:shadow-sm"}`}
                                            >
                                                <div className="flex items-center gap-2">
                                                    <span
                                                        className={`min-w-0 flex-1 truncate text-base font-semibold ${account.enabled ? "" : "text-muted-foreground"}`}
                                                        title={account.note ?? undefined}
                                                    >
                                                        {account.note || "Chưa có tên công ty"}
                                                    </span>
                                                    {account.last_auth_error || account.last_app_auth_error ? (
                                                        <Tooltip content={tooltipContentError(account.last_auth_error, account.last_app_auth_error)}>
                                                            <StatusBadge type="warning" label="Lỗi đăng nhập" />
                                                        </Tooltip>
                                                    ) : (
                                                        <StatusBadge
                                                            type={AUTH_TYPES[account.auth_status]}
                                                            label={authLabels[account.auth_status]}
                                                        />
                                                    )}
                                                </div>
                                                <div className="mt-0.5 truncate text-xs text-muted-foreground">
                                                    <span className="font-medium text-foreground">{account.tax_code}</span>
                                                    {[
                                                        "",
                                                        account.auto_sync && account.type_app,
                                                        invoiceTypesText(account.invoice_type),
                                                        account.updated_at && `Quét ${formatAgo(account.updated_at)}`,
                                                    ].filter((text) => text === "" || Boolean(text)).join(" · ")}
                                                </div>
                                                <div
                                                    className={`mt-auto flex cursor-default items-center gap-4 border-t pt-1 ${selected ? "border-primary/15" : "border-border"}`}
                                                    onClick={(e) => e.stopPropagation()}
                                                >
                                                    <AccountToggle
                                                        label="Kích hoạt"
                                                        loading={updating === "enabled"}
                                                        checked={account.enabled}
                                                        onChange={(enabled) => handleSaveAutoSync("enabled", account.tax_code, enabled, account.auto_sync, account.access_code)}
                                                    />
                                                    <AccountToggle
                                                        label="Tự động đồng bộ"
                                                        loading={updating === "autoSync"}
                                                        checked={account.auto_sync}
                                                        onChange={(autoSync) => handleSaveAutoSync("autoSync", account.tax_code, account.enabled, autoSync, account.access_code)}
                                                    />
                                                    <div className="-mr-1.5 ml-auto flex shrink-0 text-muted-foreground">
                                                        <button
                                                            type="button"
                                                            aria-label={`Xem hóa đơn của ${account.tax_code}`}
                                                            title="Xem hóa đơn"
                                                            className="grid size-6 cursor-pointer place-items-center rounded hover:bg-muted hover:text-foreground"
                                                            onClick={() => {
                                                                saveScrollPosition();
                                                                onHistoryInvoice(account.tax_code);
                                                            }}
                                                        >
                                                            <History size={14} />
                                                        </button>
                                                        <button
                                                            type="button"
                                                            aria-label={`Xóa tài khoản ${account.tax_code}`}
                                                            title="Xóa tài khoản"
                                                            className="grid size-6 cursor-pointer place-items-center rounded hover:bg-muted hover:text-primary"
                                                            onClick={() => handleDelete(account.tax_code)}
                                                        >
                                                            <Trash2 size={14} />
                                                        </button>
                                                    </div>
                                                </div>
                                            </div>
                                        </div>
                                    );
                                })}
                                <div style={{ height: offsetBottom }} />
                            </div>
                        )}
                    </div>
                </section>

                {/* Form */}
                <section className="flex min-h-0 flex-col border border-border rounded-lg bg-white">
                    <div className="flex shrink-0 items-center justify-between
                        border-b border-border px-4 py-3 h-9">
                        <div className="flex items-center gap-2 text-xs
                                font-semibold
                                text-muted-foreground">
                            <KeyRound size={14} />
                            {isEdit ? "Thông tin tài khoản" : "Thêm tài khoản"}
                        </div>
                        <button
                            type="button"
                            onClick={handleNew}
                            className="text-sm font-medium text-primary
                                            hover:underline hover:cursor-pointer"
                        >
                            + Thêm tài khoản
                        </button>
                    </div>

                    <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-3 pt-3.5 pb-3 scrollbar-hide">
                        {/* Tax credentials */}
                        <div className="space-y-3">
                            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                                <Input
                                    ref={refInput}
                                    label="Mã số thuế"
                                    disabled={isEdit}
                                    sizeInput="xs"
                                    labelPosition="border"
                                    required
                                    value={form.tax_code}
                                    onChange={(e) =>
                                        updateField("tax_code", e.target.value)
                                    }
                                />

                                <DateInput
                                    label="Ngày bắt đầu đồng bộ"
                                    sizeInput="xs"
                                    labelPosition="border"
                                    required
                                    value={form.start_date ?? ""}
                                    onChange={(value) =>
                                        updateField("start_date", value ?? "")
                                    }
                                />

                                {/* <Input
                                    label="Tên đăng nhập"
                                    disabled={isEdit}
                                    sizeInput="xs"
                                    labelPosition="border"
                                    required
                                    value={form.username}
                                    onChange={(e) =>
                                        updateField("username", e.target.value)
                                    }
                                /> */}

                                <Input
                                    label={<div className="flex gap-1 items-center">
                                        <span>Mật khẩu thuế</span>
                                        <Tooltip title="Nhập để cập nhật mật khẩu" subTitle={isEdit ? "(nếu để trắng thì hệ thống giữ nguyên mật khẩu cũ))" : undefined}> <MessageCircleMore size={12} className="text-info" /></Tooltip>
                                    </div>}
                                    password
                                    // placeholder="Mật khẩu truy cập..."
                                    sizeInput="xs"
                                    labelPosition="border"
                                    required={!isEdit}
                                    value={form.password_key}
                                    onChange={(e) =>
                                        updateField("password_key", e.target.value)
                                    }
                                />
                                <div className="flex items-center justify-end">
                                    <Switch
                                        label="Kích hoạt"
                                        labelClass="text-xs"
                                        // description="Cho phép worker xử lý tài khoản này"
                                        checked={form.enabled}
                                        onChange={(value) =>
                                            updateField("enabled", value)
                                        }
                                    />
                                </div>
                            </div>
                            <Input
                                label="Công ty"
                                disabled={true}
                                sizeInput="xs"
                                labelPosition="border"
                                value={form.note ?? ""}
                                onChange={(e) =>
                                    updateField("note", e.target.value)
                                }
                            />
                            <InvoiceTypeCheckbox
                                value={form.invoice_type}
                                onChange={(value) => updateField("invoice_type", value)}
                            />
                        </div>

                        <div className="border-t border-border" />
                        <Switch
                            label="Tự động đồng bộ"
                            labelClass="text-xs"
                            description="Cho phép worker xử lý đồng bộ"
                            checked={form.auto_sync}
                            onChange={(value) =>
                                updateField("auto_sync", value)
                            }
                        />
                        {/* Target app */}
                        <div className="space-y-3">

                            <Field label="Ứng dụng đích" required>
                                <div className="flex h-8 items-center gap-0.5 rounded-sm border border-(--border) px-1 pt-1 pb-0.5">
                                    {TARGET_APPS.map((app) => (
                                        <button
                                            key={app}
                                            type="button"
                                            aria-pressed={form.type_app === app}
                                            onClick={() => {
                                                if (app === "vaShop") updateField("org_unit", "VP");
                                                updateField("type_app", app);
                                            }}
                                            className={`flex h-5.5 flex-1 cursor-pointer items-center justify-center gap-1.5
                                                rounded font-medium transition-colors ${form.type_app === app
                                                    ? "bg-primary-soft text-primary"
                                                    : "text-muted-foreground hover:text-foreground"}`}
                                        >
                                            {form.type_app === app && <Check size={13} />}
                                            {app}
                                        </button>
                                    ))}
                                </div>
                            </Field>

                            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                                <Input
                                    label={label_access_code}
                                    sizeInput="xs"
                                    labelPosition="border"
                                    required
                                    value={form.access_code}
                                    onChange={(e) =>
                                        updateField("access_code", e.target.value)
                                    }
                                />

                                <Input
                                    label="Tài khoản ứng dụng"
                                    sizeInput="xs"
                                    labelPosition="border"
                                    required
                                    value={form.user_app ?? ""}
                                    onChange={(e) =>
                                        updateField("user_app", e.target.value)
                                    }
                                />

                                <Input
                                    label={<div className="flex gap-1 items-center">
                                        <span>Mật khẩu ứng dụng</span>
                                        <Tooltip title="Nhập để cập nhật mật khẩu" subTitle={isEdit ? "(nếu để trắng thì hệ thống giữ nguyên mật khẩu cũ))" : undefined}> <MessageCircleMore size={12} className="text-info" /></Tooltip>
                                    </div>}
                                    password
                                    sizeInput="xs"
                                    labelPosition="border"
                                    value={form.pass_app_key ?? ""}
                                    // placeholder="Mật khẩu áp dụng..."
                                    onChange={(e) =>
                                        updateField("pass_app_key", e.target.value)
                                    }
                                />


                                {["vaOnline", "vaOne"].includes(form.type_app) ?
                                    <div className="group relative flex-1">
                                        <BorderLabel>Đơn vị dữ liệu</BorderLabel>
                                        <div className="flex gap-1 items-center">
                                            <ComboPopup
                                                value={orgUnits.find(i => i.id === form.org_unit)}
                                                data={orgUnits}
                                                placement="bottom-start"
                                                className="min-w-0 flex-1 h-8"
                                                onClear={() => {
                                                    updateField("org_unit", "")
                                                }}
                                                onSelect={(item) => {
                                                    updateField("org_unit", item.id)
                                                }}

                                                renderDisplay={(item) => <span className="text-xs px-2">{form.org_unit}</span>}
                                                renderItem={(item) => <BusinessInfo id={item?.id} value={item?.value} tax_code={item?.tax_code} />}
                                            />
                                            <Tooltip title="Lấy danh sách đơn vị"><Button variant="secondary" icon={
                                                <RotateCw size={15} className={isCheckingLoginApp ? "animate-spin" : undefined} />
                                            } disabled={isCheckingLoginApp} iconOnly={true} onClick={() => handleCheckLoginApp()} /></Tooltip>
                                        </div>
                                    </div> : <div />}
                            </div>

                            <div className="flex items-center gap-1">
                                <Input
                                    label="Đường dẫn (API) truy cập (cài riêng mới phải nhập)"
                                    placeholder={"ví dụ: http://192.168.1.123:9999"}
                                    sizeInput="xs"
                                    labelPosition="border"
                                    value={form.url_api ?? ""}
                                    onChange={(e) =>
                                        updateField("url_api", e.target.value)
                                    }
                                />
                                {/* Chỉ trang http:// mới bị Chrome chặn kết nối tới plugin. */}
                                {/^\s*http:\/\//i.test(form.url_api ?? "") && (
                                    <Tooltip title="Tạo file mở web trên Desktop">
                                        <Button
                                            variant="secondary"
                                            icon={<FileDown size={15} />}
                                            iconOnly
                                            aria-label="Tạo file mở web trên Desktop"
                                            onClick={() => createChromeLauncher(form.url_api ?? "", form.type_app)}
                                        />
                                    </Tooltip>
                                )}
                            </div>
                        </div>

                        {/* Error */}
                        {/* {displayError && (
                            <div className="flex items-start gap-2 rounded border
                                border-red-200 bg-red-50 p-3 text-sm text-red-700">
                                <CircleAlert size={16} className="mt-0.5 shrink-0" />
                                <span>{displayError}</span>
                            </div>
                        )} */}
                    </div>

                    {/* Form actions */}
                    {loading ? <div className="flex justify-center py-2"><Loading /></div> : <footer className="flex shrink-0 flex-wrap justify-end items-center gap-2
                        border-t border-border bg-muted/20 p-2">
                        {/* <Button icon={<RefreshCw size={15} />} onClick={handleNew} className="rounded-full" variant="secondary">
                            Làm mới
                        </Button> */}
                        <Button icon={isEdit ? <Save size={15} /> : <Plus size={15} />} onClick={handleSave} >
                            {isEdit ? "Lưu thay đổi" : "Thêm tài khoản"}
                        </Button>
                    </footer>}
                </section>
            </div>
        </div>
    );
}
