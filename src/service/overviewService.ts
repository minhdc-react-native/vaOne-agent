import { invoke } from "@tauri-apps/api/core";

export interface IInvoiceCounts {
    total: number;
    pending_detail: number;
    failed_detail: number;
    pending_upload: number;
    failed_upload: number;
}

export interface IOverviewAccount {
    tax_code: string;
    name: string | null;
    enabled: boolean;
    auto_sync: boolean;
    type_app: string;
    last_scan_at: string | null;
    auth_error: string | null;
    app_auth_error: string | null;
    counts: IInvoiceCounts;
    daily: IOverviewDay[];
    read_error: string | null;
}

export interface IOverviewDay {
    date: string;
    purchase: number;
    sale: number;
}

export interface IOverview {
    accounts: IOverviewAccount[];
}

export const overviewService = {
    get: () => invoke<IOverview>("get_overview"),
};
