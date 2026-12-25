import { invoke } from "@tauri-apps/api/core";

export interface ISyncSettings {
    tax_delay_ms: number;
    tax_poll_secs: number;
    tax_retry_secs: number;
    tax_cooldown_secs: number;
    tax_auto_slowdown: boolean;
    upload_delay_ms: number;
    upload_batch_size: number;
    upload_retry_secs: number;
}

export interface ISyncSettingsView {
    current: ISyncSettings;
    defaults: ISyncSettings;
    min: ISyncSettings;
    max: ISyncSettings;
    /** Các mã số thuế đang bị gọi chậm lại do vừa bị chặn. */
    slowed: { tax_code: string; delay_ms: number }[];
}

export const syncSettingsService = {
    get: () => invoke<ISyncSettingsView>("get_sync_settings"),
    save: (settings: ISyncSettings) => invoke<void>("save_sync_settings", { settings }),
};
