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

const LOGIN_TIMEOUT_SECONDS = 30;

/** Người dùng bấm đăng nhập: như requestSupplierToken nhưng không chờ quá lâu. */
export async function loginSupplier(account: IActiveSupplier) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const timeout = new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject("TIMEOUT"), LOGIN_TIMEOUT_SECONDS * 1000);
    });
    try {
        return await Promise.race([requestSupplierToken(account), timeout]);
    } finally {
        clearTimeout(timer);
    }
}

/** Nội dung lỗi máy chủ trả về, dạng { message: string | { name, message } }; không phải JSON thì lấy nguyên văn. */
function serverMessage(body: string) {
    try {
        const data = JSON.parse(body);
        const message = data?.message?.message ?? data?.message ?? data?.error;
        return typeof message === "string" ? message : body;
    } catch {
        // Trang lỗi HTML không giúp gì cho người dùng.
        return body.trimStart().startsWith("<") ? "" : body;
    }
}

/** Đổi lỗi của lệnh http_get/http_post thành câu cho người dùng, kèm nội dung lỗi gốc. */
export function supplierLoginError(e: unknown) {
    const error = e instanceof Error ? e.message : String(e);
    if (error === "TIMEOUT") return `Máy chủ nhà cung cấp không phản hồi sau ${LOGIN_TIMEOUT_SECONDS} giây. Vui lòng thử lại sau.`;

    const [, status, body] = /^HTTP (\d+)[^:]*:?\s*([\s\S]*)$/.exec(error) ?? [];
    if (status) {
        const summary = /IncorrectUsernameError|IncorrectPasswordError/.test(body) || status === "401"
            ? "Sai tên đăng nhập hoặc mật khẩu"
            : "Máy chủ nhà cung cấp báo lỗi";
        const message = serverMessage(body).trim();
        return `${summary} (HTTP ${status})${message ? `: ${message}` : "."}`;
    }
    if (error.startsWith("error sending request")) return `Không kết nối được máy chủ nhà cung cấp: ${error}`;
    return `Đăng nhập không thành công: ${error}`;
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
