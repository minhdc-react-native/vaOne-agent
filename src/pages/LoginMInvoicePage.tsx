import { invoke } from "@tauri-apps/api/core";
import { hideWindow, IWindowConfig } from "../components/AppWindow";
import SupplierLoginForm from "../components/SupplierLoginForm";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getDelayRequest, ILogin, useAppStore } from "../stores/app.store";
import { useLocation } from "react-router-dom";
import { findActiveSupplier, requestSupplierToken } from "../service/supplierLogin";
import { dialog } from "../service/dialog.service";
import { mInvoiceService } from "../api/services/mInvoice.service";
interface IProgs {
    params: Record<string, any>
}
export default function LoginMInvoicePage({ params }: IProgs) {
    const location = useLocation();
    const login = useAppStore(s => s.login);
    const setLogin = useAppStore(s => s.setLogin);
    const savePassword = useAppStore((s) => s.savePassword);

    const getInvoice = useCallback(async (login: ILogin) => {
        await hideWindow();
        if (!params.type) return;
        // Web vaShop yêu cầu: tải về rồi nhờ web lưu, như luồng cơ quan thuế.
        if (params.storeCode !== undefined) {
            await invoke("start_supplier_web_sync", {
                request: {
                    source: "M-SMI",
                    taxCode: login.taxCode,
                    storeCode: params.storeCode,
                    username: login.username,
                    invoiceType: params.type,
                    fromDate: params.fromDate,
                    toDate: params.toDate,
                    token: login.token,
                    password: login.password,
                },
            });
            return;
        }
        const delay = getDelayRequest();
        await invoke("call_emit_event", {
            event: "LOGIN_SOURCE_INVOICE",
            tenantId: params.tenantId,
            data: {
                source: "M-SMI",
                username: login.username,
                taxCode: login.taxCode
            },
        });
        await invoke("start_m_invoice_sync", {
            tenantId: params.tenantId,
            orgUnitId: params.orgUnitId,
            invoiceType: params.type,
            fromDate: params.fromDate,
            toDate: params.toDate,
            token: login.token,
            delay: 100,
            taxCode: login.taxCode,
        });
    }, [params]);

    // Phiên đăng nhập là của đúng nhà cung cấp, đúng tài khoản này.
    const loggedIn = login?.source === "M-SMI"
        && login.taxCode === params.taxCode && login.username === params.username;
    const reConnect = useRef(params.reConnect);
    // Đã xong việc của trang này: đăng xuất sau đó cũng không hiện lại form.
    const handedOver = useRef(false);

    // Hết phiên nhưng còn mật khẩu đã lưu: tự đăng nhập, không được thì mới hiện form.
    const [active] = useState(() => params.autoLogin && params.reConnect
        ? findActiveSupplier("M-SMI", params.taxCode, params.username)
        : null);
    const [restoring, setRestoring] = useState(!!active);
    const restoreStarted = useRef(false);
    useEffect(() => {
        if (!active || restoreStarted.current) return;
        restoreStarted.current = true;
        requestSupplierToken(active)
            .then((res) => { if (res) saveLogin(res, active.password); })
            .catch((e) => console.error("[supplier-login]", e))
            .finally(() => setRestoring(false));
    }, []);

    useEffect(() => {
        if (loggedIn && !reConnect.current && !handedOver.current) {
            handedOver.current = true;
            invoke("set_current_route", {
                route: location.pathname,
            });
            getInvoice(login);
            return;
        }
    }, [login, location.key]);

    const handleLogin = async (password: string, remember: boolean) => {
        const res = await mInvoiceService.apiToken({
            taxCode: params.taxCode,
            username: params.username,
            password,
        });
        if (!res) return;
        if (!res.token) {
            await dialog.error("Tài khoản chưa có mã truy cập (API token). Vui lòng tạo trên trang M-Invoice rồi đăng nhập lại!");
            return;
        }
        saveLogin(res, remember ? password : "");
    };

    const saveLogin = (res: { token: string; id: string }, password: string) => {
        reConnect.current = false;
        setLogin({
            tenantId: params.tenantId,
            source: "M-SMI",
            taxCode: params.taxCode,
            username: params.username,
            password,
            token: res.token,
            idAccount: res.id,
            reConnect: true,
            info: {
                invoiceType: params.type,
                fromDate: params.fromDate,
                toDate: params.toDate,
            }
        });
    };

    const config: IWindowConfig = useMemo(() => { return { name: "loginMInvoice" } }, [])

    if (restoring || handedOver.current || (loggedIn && !reConnect.current)) {
        return null;
    }

    return (
        <SupplierLoginForm
            config={config}
            name="M-Invoice (M-SMI)"
            logo="/m-invoice.png"
            taxCode={params.taxCode}
            username={params.username}
            defaultPassword={savePassword?.[params.username] ?? ""}
            onLogin={handleLogin}
        />
    );
}
