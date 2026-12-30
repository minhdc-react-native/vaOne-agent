import { invoke } from "@tauri-apps/api/core";
import { delay } from "../lib/utils";
import { syncSettingsService } from "./syncSettingsService";

export interface IWebAppStats {
    /** false: chưa khai báo mã số thuế này trong tray. */
    found: boolean;
    enabled?: boolean;
    autoSync?: boolean;
    /** Tự động đồng bộ về chính cửa hàng này. */
    autoSyncHere?: boolean;
    /** Tray không tự đẩy (không bật, hoặc bật mà đang tạm dừng): được đồng bộ qua web. */
    webCanSync?: boolean;
    typeApp?: string;
    total?: number;
    pendingDetail?: number;
    unsynced?: number;
    failed?: number;
}

/** Một cửa hàng đang mở web; nhiều tab của cùng cửa hàng tính là một. */
export interface IWebApp {
    taxCode: string;
    storeCode: string;
    origin: string;
    tabs: number;
    connectedAt: string;
    name: string | null;
    stats: IWebAppStats | null;
    error: string | null;
}

export interface IInvoiceKey {
    invoiceType: number;
    invoiceKey: string;
}

export interface IUnsyncedInvoice extends IInvoiceKey {
    khhdon: string | null;
    shdon: number | null;
    invoiceDate: string;
    partnerTaxCode: string | null;
    partnerName: string | null;
    tgtttbso: number | null;
    uploadError: string | null;
}

export interface IUnsyncedFilter {
    invoiceType?: number;
    /** YYYY-MM-DD */
    fromDate?: string;
    toDate?: string;
}

export interface INavCounts {
    accounts: number;
    webApps: number;
}

interface IBatchResult {
    saved: number;
    failed: number;
    error?: string | null;
}

/** Lỗi liên tiếp chừng này lô thì dừng (mất mạng, hết quyền...). */
const MAX_FAILED_BATCHES = 3;

/** Lỗi từ backend dạng { code, message } hoặc chuỗi. */
export const webAppErrorText = (error: unknown): string =>
    (error as { message?: string } | null)?.message || String(error);

export const webAppService = {
    /** Số hiện trên thanh điều hướng. */
    counts: () => invoke<INavCounts>("get_nav_counts"),

    list: () => invoke<IWebApp[]>("get_web_apps"),

    /** Các trang web cài riêng được phép kết nối vì đã tạo file mở trên Desktop. */
    allowedOrigins: () => invoke<string[]>("get_web_origins"),

    /** Hết quyền ngay, tab đang mở cũng bị ngắt. */
    removeOrigin: (origin: string) => invoke<void>("remove_web_origin", { origin }),

    unsynced: (taxCode: string, filter: IUnsyncedFilter, page: number, pageSize: number) =>
        invoke<{ items: IUnsyncedInvoice[]; total: number }>("get_unsynced_invoices", { taxCode, filter, page, pageSize }),

    unsyncedKeys: (taxCode: string, filter: IUnsyncedFilter) =>
        invoke<IInvoiceKey[]>("get_unsynced_keys", { taxCode, filter }),

    /**
     * Nhờ web app đang mở lưu từng lô hóa đơn. Lô lỗi được ghi nhận rồi chạy tiếp.
     * Cỡ lô và khoảng nghỉ đọc lại trước mỗi lô nên đổi ở Cài đặt là có hiệu lực ngay.
     */
    async sync(
        { taxCode, storeCode }: Pick<IWebApp, "taxCode" | "storeCode">,
        keys: IInvoiceKey[],
        options: { onProgress: (done: number, restMs: number) => void; isCancelled: () => boolean },
    ): Promise<IBatchResult> {
        const result: IBatchResult = { saved: 0, failed: 0 };
        let failedBatches = 0;
        let done = 0;
        while (done < keys.length && failedBatches < MAX_FAILED_BATCHES && !options.isCancelled()) {
            const { upload_batch_size, upload_delay_ms } = (await syncSettingsService.get()).current;
            const chunk = keys.slice(done, done + upload_batch_size);
            const batch = await invoke<IBatchResult>("sync_invoices_via_web", {
                taxCode, storeCode, keys: chunk,
            });
            result.saved += batch.saved;
            result.failed += batch.failed;
            if (batch.error) result.error = batch.error;
            failedBatches = batch.failed ? failedBatches + 1 : 0;
            done += chunk.length;
            // Lô toàn hóa đơn đã đồng bộ từ trước thì không đẩy gì nên không cần nghỉ.
            const pushed = batch.saved + batch.failed > 0;
            const restMs = pushed && done < keys.length && failedBatches < MAX_FAILED_BATCHES ? upload_delay_ms : 0;
            options.onProgress(done, restMs);
            const deadline = Date.now() + restMs;
            while (Date.now() < deadline && !options.isCancelled()) {
                await delay(Math.min(200, deadline - Date.now()));
            }
        }
        return result;
    },
};
