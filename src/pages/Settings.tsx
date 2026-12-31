import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
    enable,
    disable,
    isEnabled,
} from "@tauri-apps/plugin-autostart";

import AppWindow, { IWindowConfig } from "../components/AppWindow";
import Switch from "../components/Switch";

import { showNotification } from "../lib/notification";
import { UpdateCard } from "../features/UpdateCard";
import { SyncSettingsCard } from "../features/SyncSettingsCard";

interface AgentInfo {
    name: string;
    version: string;
}

export default function SettingsPage() {
    const [info, setInfo] = useState<AgentInfo>();

    const [autoStart, setAutoStart] = useState(false);
    const [savingAutoStart, setSavingAutoStart] = useState(false);

    const loadData = async () => {
        try {
            const enabled = await isEnabled();

            setAutoStart(enabled);

            const agent =
                await invoke<AgentInfo>("get_agent_info");

            setInfo(agent);
        } catch (err) {
            console.error(err);
        }
    };

    useEffect(() => {
        loadData();

        const reload = () => loadData();

        window.addEventListener(
            "settings-open",
            reload
        );

        return () => {
            window.removeEventListener(
                "settings-open",
                reload
            );
        };
    }, []);

    // Đổi là lưu ngay; lỗi thì trả công tắc về trạng thái cũ.
    const handleAutoStartChange = async (enabled: boolean) => {
        setAutoStart(enabled);
        setSavingAutoStart(true);
        try {
            await (enabled ? enable() : disable());
            showNotification({
                type: "success",
                message: enabled ? "Đã bật tự khởi động" : "Đã tắt tự khởi động",
            });
        } catch (err) {
            setAutoStart(!enabled);
            showNotification({ type: "error", message: `Không lưu được cài đặt tự khởi động: ${err}` });
        } finally {
            setSavingAutoStart(false);
        }
    };

    const config: IWindowConfig = useMemo(() => { return { name: "settings" } }, [])

    if (!info) {
        return (
            <AppWindow title="Cài đặt" config={config}>
                <div className="flex h-full w-full items-center justify-center">
                    Đang tải...
                </div>
            </AppWindow>
        );
    }

    return (
        <AppWindow title="Cài đặt" config={config}>
            <div className="grid h-full w-full grid-cols-2 content-start gap-2 bg-background p-2">
                <div className="space-y-3 rounded-lg border border-border bg-white p-4">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="text-lg flex text-gray-500"><span className="pr-1 font-semibold text-primary">vaOne</span>plugin</div>
                        <span className="rounded-full bg-primary-soft px-2.5 py-1 text-xs font-semibold whitespace-nowrap text-primary">Bản quyền © VACOM.,JSC</span>
                    </div>
                    <Switch
                        label="Tự khởi động"
                        description="Mở ứng dụng khi đăng nhập vào máy."
                        checked={autoStart}
                        disabled={savingAutoStart}
                        onChange={handleAutoStartChange}
                    />
                </div>
                <UpdateCard version={info.version} />
                <SyncSettingsCard />
            </div>
        </AppWindow>
    );
}