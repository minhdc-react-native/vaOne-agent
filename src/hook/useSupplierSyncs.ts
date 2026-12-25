import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTauriEvent } from "./useTauriEvent";

/** Một lượt đồng bộ hóa đơn từ nhà cung cấp do web vaShop yêu cầu. */
export interface ISupplierSync {
    id: number;
    taxCode: string;
    storeCode: string;
    source: "M-SMI" | "M-INVOICE" | "SAVE-INVOICE";
    /** Tên đăng nhập đã dùng; lịch sử của bản cũ không có. */
    account: string;
    invoiceType: number;
    /** YYYY-MM-DD */
    fromDate: string;
    toDate: string;
    status: "waitingLogin" | "fetching" | "saving" | "waitingWeb" | "done" | "partial" | "cancelled" | "failed";
    /** null: chưa tải xong nên chưa biết tổng số. */
    total: number | null;
    /** Số hóa đơn đúng loại đã tải về. */
    found: number;
    saved: number;
    failed: number;
    /** Chưa ký hoặc không phải hóa đơn điện tử. */
    skipped: number;
    /** Tối đa 100 hóa đơn lỗi đầu tiên. */
    failures: { serial: string; number: string; error: string }[];
    /** Số hóa đơn gửi lại được ngay, không phải tải lại. */
    retryable: number;
    /** Số lô đã gửi sang web. */
    batches: number;
    batchSize: number | null;
    errorCode: "LOGIN_EXPIRED" | "CONFIG" | "FETCH" | "SAVE" | null;
    error: string | null;
    startedAt: string;
    finishedAt: string | null;
}

export const isRunning = ({ status }: ISupplierSync) => status === "fetching" || status === "saving" || status === "waitingWeb";

export const cancelSupplierSync = (id: number) => invoke("cancel_supplier_sync", { id });

export const retrySupplierSync = (id: number) => invoke("retry_supplier_sync", { id });

/** Tài khoản nhà cung cấp đang đăng nhập; mỗi lúc chỉ một phiên. */
export interface ISupplierSession {
    source: ISupplierSync["source"];
    taxCode: string;
    username: string;
}

/** Phiên biết gần nhất, để menu không nháy về mặc định mỗi lần chuyển trang. */
let lastSession: ISupplierSession | null = null;

export function useSupplierSession() {
    const [session, setSession] = useState(lastSession);
    const received = useRef(false);

    useTauriEvent<ISupplierSession | null>("supplier-session", (next) => {
        received.current = true;
        setSession(next);
    });

    useEffect(() => {
        invoke<ISupplierSession | null>("get_supplier_session")
            // Event nhận được trong lúc chờ là dữ liệu mới hơn.
            .then((current) => { if (!received.current) setSession(current); })
            .catch((err) => console.error("[supplier sync]", err));
    }, []);

    useEffect(() => { lastSession = session; }, [session]);

    return session;
}

/** Các lượt gần đây, mới nhất trước, cập nhật theo thời gian thực. */
export function useSupplierSyncs() {
    const [syncs, setSyncs] = useState<ISupplierSync[] | null>(null);
    const [error, setError] = useState<string | null>(null);

    const known = useRef(new Set<number>());
    /** Tin nhận được trong lúc chờ tải danh sách, mới hơn danh sách đó. */
    const newer = useRef(new Map<number, ISupplierSync>());

    // Lượt mới có thể đẩy lượt cũ ra khỏi lịch sử nên tải lại cả danh sách.
    const reload = useCallback(async () => {
        newer.current.clear();
        try {
            const list = await invoke<ISupplierSync[]>("get_supplier_syncs");
            known.current = new Set(list.map((item) => item.id));
            setSyncs(list.map((item) => newer.current.get(item.id) ?? item));
            setError(null);
        } catch (err) {
            setError(String(err));
        }
    }, []);

    useTauriEvent<ISupplierSync>("supplier-sync", (sync) => {
        if (!known.current.has(sync.id)) {
            known.current.add(sync.id);
            void reload();
            return;
        }
        newer.current.set(sync.id, sync);
        setSyncs((prev) => prev?.map((item) => (item.id === sync.id ? sync : item)) ?? prev);
    });

    useEffect(() => { void reload(); }, [reload]);

    return { syncs, error };
}
