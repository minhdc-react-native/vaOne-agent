import { mInvoiceService } from "../api/services/mInvoice.service";
import { saveInvoiceService } from "../api/services/saveInvoice.service";
import { syncSettingsService } from "./syncSettingsService";
import { IActiveSupplier, useAppStore } from "../stores/app.store";

/** Chờ trước mỗi lần thử: máy vừa bật có thể chưa có mạng. */
const RETRY_SECONDS = [0, 10, 30, 60];

const isSame = (a: IActiveSupplier | null, b: IActiveSupplier) =>
    a?.source === b.source && a.taxCode === b.taxCode && a.username === b.username;

/** Tài khoản đang dùng, nếu đúng là tài khoản này và người dùng đã lưu mật khẩu. */
export function findActiveSupplier(source: string, taxCode: string, username: string) {
    const active = useAppStore.getState().activeSupplier;
    return active?.source === source && active.taxCode === taxCode && active.username === username ? active : null;
}

/** Xin token mà không hiện hộp thoại lỗi; null: tài khoản không có token cho mã số thuế này. */
export async function requestSupplierToken({ source, taxCode, username, password }: IActiveSupplier) {
    const service = source === "SAVE-INVOICE" ? saveInvoiceService : mInvoiceService;
    const { token, id } = await service.requestToken({ taxCode, username, password });
    return token && id ? { token, id } : null;
}

/** Ứng dụng vừa mở thì phần nền có thể chưa sẵn sàng trả cấu hình. */
async function shouldKeepSession() {
    for (let attempt = 0; attempt < 10; attempt++) {
        try {
            return (await syncSettingsService.get()).current.keep_supplier_session;
        } catch {
            await new Promise((resolve) => setTimeout(resolve, 1000));
        }
    }
    return false;
}

/** Mở lại ứng dụng, nếu Cài đặt bật duy trì kết nối: tạo lại phiên của nhà cung cấp đang dùng lúc thoát. */
export async function restoreSupplierSession() {
    const active = useAppStore.getState().activeSupplier;
    if (!active || !(await shouldKeepSession())) return;
    // Đăng nhập nơi khác hoặc đăng xuất trong lúc chờ thì thôi.
    const outdated = () => {
        const state = useAppStore.getState();
        return !!state.login || !isSame(state.activeSupplier, active);
    };
    for (const seconds of RETRY_SECONDS) {
        await new Promise((resolve) => setTimeout(resolve, seconds * 1000));
        if (outdated()) return;
        try {
            const res = await requestSupplierToken(active);
            if (outdated()) return;
            if (!res) break;
            useAppStore.getState().setLogin({
                ...active,
                tenantId: `web-sync:${active.taxCode}`,
                token: res.token,
                idAccount: res.id,
                reConnect: true,
                info: {},
            });
            return;
        } catch (e) {
            console.error("[supplier-login]", e);
            // Bị từ chối (đổi mật khẩu...): không thử tiếp để tránh khóa tài khoản.
            if (/^HTTP 4(?!08|29)/.test(String(e))) break;
            if (seconds === RETRY_SECONDS[RETRY_SECONDS.length - 1]) return;
        }
    }
    if (!outdated()) useAppStore.getState().clearSupplier();
}
