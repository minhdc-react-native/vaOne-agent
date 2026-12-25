import { create } from "zustand";
import { persist } from "zustand/middleware";
import { mInvoiceService } from "../api/services/mInvoice.service";
export interface ILogin {
    tenantId: string,
    source: string;
    username: string;
    password: string;
    token: string;
    reConnect: boolean;
    taxCode: string;
    idAccount: string;
    info: any
}

/** Tài khoản nhà cung cấp đang dùng, để tự đăng nhập lại khi mở ứng dụng. */
export type IActiveSupplier = Pick<ILogin, "source" | "taxCode" | "username" | "password">;

const isSupplier = (source?: string) => source === "M-SMI" || source === "SAVE-INVOICE";

interface ISyncProgress {
    completed: number;
    total: number;
    invoice: {
        invoiceDate: string;
        invoiceNumber: number | null;
        invoiceSerial: string;
    } | null;
}

interface IAppState {
    autostartInitialized: boolean,
    setAutostartInitialized: (autostartInitialized: boolean) => void;
    delayRequest: number;
    setDelayRequest: (delayRequest: number) => void;

    savePassword: Record<string, string>;
    setLogin: (login: ILogin | null) => void;
    login: ILogin | null;

    /** null: chưa đăng nhập, đã đăng xuất hoặc người dùng không lưu mật khẩu. */
    activeSupplier: IActiveSupplier | null;
    clearSupplier: () => void;

    /** Tài khoản đang lọc ở trang Tổng quan; rỗng là tất cả. */
    overviewTaxCode: string;
    setOverviewTaxCode: (overviewTaxCode: string) => void;

    syncProgress: ISyncProgress | null;
    setSyncProgress: (payload: Record<string, any>) => void;
    openOverlay: boolean;
    setOpenOverlay: (openOverlay: boolean) => void;
}
export const useAppStore = create<IAppState>()(
    persist(
        (set) => ({
            autostartInitialized: false,
            setAutostartInitialized: (autostartInitialized) => set({ autostartInitialized }),
            delayRequest: 1500,
            setDelayRequest: (value) =>
                set({ delayRequest: value }),

            savePassword: {},
            setLogin: (login: ILogin | null) => set((state) => ({
                savePassword: login ? {
                    ...state.savePassword,
                    [login.username]: login.password
                } : {
                    ...state.savePassword
                },
                login: login,
                activeSupplier: login && isSupplier(login.source)
                    ? login.password
                        ? { source: login.source, taxCode: login.taxCode, username: login.username, password: login.password }
                        : null
                    : state.activeSupplier,
            })),
            login: null,
            activeSupplier: null,
            clearSupplier: () => set((state) => ({
                activeSupplier: null,
                login: isSupplier(state.login?.source) ? null : state.login,
            })),
            overviewTaxCode: "",
            setOverviewTaxCode: (overviewTaxCode) => set({ overviewTaxCode }),
            syncProgress: null,
            setSyncProgress: (payload: Record<string, any> | null) => set((state) => ({
                syncProgress: payload ? {
                    completed: 0,
                    total: 0,
                    invoice: null,
                    ...(state.syncProgress || {}),
                    ...payload
                } : null,
            })),
            openOverlay: false,
            setOpenOverlay: (openOverlay) => set({ openOverlay })
        }),
        {
            name: "app-storage",
            partialize: (state) => ({
                autostartInitialized: state.autostartInitialized,
                delayRequest: state.delayRequest,
                savePassword: state.savePassword,
                activeSupplier: state.activeSupplier,
                overviewTaxCode: state.overviewTaxCode
            })
        }
    )
);

export const getTokenTct = () => useAppStore.getState().login?.token;
export const getSavePassword = () => useAppStore.getState().savePassword;
export const getDelayRequest = () => useAppStore.getState().delayRequest;