import { useEffect, type ReactNode } from "react";
import { X } from "lucide-react";
import Button from "./Button";
import { trayApi } from "../api/axios/axiosClient";
import { useEscape } from "../hook/useEscape";
import { useLocation } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
import { IconLucide, IconName } from "./IconLucide";
import { Tooltip } from "./Tooltip/Tooltip";
import { getCurrentWindow } from "@tauri-apps/api/window";
import clsx from "clsx";
import { NavRail } from "./NavRail";
type IWindowName = 'splash' | 'report' | 'settings' | 'loginTct' | 'getInvoiceTct' | 'loginMInvoice' |
    'loginSaveInvoice' | 'loginEmpty' | 'blank' | 'update' | 'quit' | 'taxConfig' | 'historyInvoice' | 'progressTask' | 'dashboard' | 'webApps' | 'supplierSync';

const SHELL_PAGES: IWindowName[] = ['dashboard', 'taxConfig', 'historyInvoice', 'webApps', 'supplierSync', 'settings'];

export interface IWindowConfig {
    name: IWindowName;
    show?: boolean;
};
interface AppWindowProps {
    config: IWindowConfig;
    icon?: IconName,
    title?: string;
    children: ReactNode;
    content?: ReactNode;
    disableClose?: boolean;
    callBack?: {
        beforeClose?: () => Promise<void>;
        onConfirm?: () => Promise<boolean>;
        onClose?: () => void;
    }
}
export const hideWindow = async (callBack?: {
    beforeClose?: () => Promise<void>;
    onConfirm?: () => Promise<boolean>;
    onClose?: () => void;
}) => {
    if (callBack?.onConfirm) {
        const confirmed = await callBack.onConfirm();
        if (!confirmed) return;
    }
    if (callBack?.beforeClose) await callBack.beforeClose();

    const currentWindow = getCurrentWindow();

    if (currentWindow.label === "main") {
        // Giữ cơ chế cũ cho cửa sổ chính.
        await trayApi.post("/open_tray_page", {
            route: "/blank",
            data: {},
        });
    } else {
        // Đóng đúng cửa sổ hiện tại, không tác động main.
        await currentWindow.close();
    }

    callBack?.onClose?.();
};

export default function AppWindow({
    config,
    icon,
    title,
    children,
    content,
    disableClose = false,
    callBack
}: AppWindowProps) {
    const location = useLocation();

    // useEscape(hideWindow, !disableClose, callBack);

    useEffect(() => {
        const pathname = location.pathname;

        // if (
        //     pathname === "/progress-task" ||
        //     pathname.startsWith("/history-invoice")
        // ) {
        //     return;
        // }

        if (pathname === "/progress-task") {
            return;
        }

        const path = pathname.split("/").slice(0, 2).join("/");

        invoke("set_current_route", {
            route: path,
        });
    }, [location.pathname]);

    useEffect(() => {
        invoke("page_ready", { ...config });
    }, [config]);

    return (
        <div
            className="
                flex
                h-screen
                flex-col
                bg-white
            "
        >
            {/* Title Bar */}
            <header
                className="
                    flex
                    gap-2
                    h-9
                    items-center
                    justify-between
                    border-b
                    border-gray-200
                    px-3
                    select-none
                    shrink-0
                "
            >
                {icon && <IconLucide
                    name={icon} size={18}
                />}
                {title && <span
                    data-tauri-drag-region
                    className="cursor-pointer flex-1 text-sm font-semibold text-gray-800"
                >
                    {title}
                </span>}
                {content}
                {!disableClose && <Tooltip title="Thoát"><Button
                    // disabled={disableClose}
                    onClick={() => {
                        hideWindow(callBack);
                    }} variant="ghost"
                    iconOnly icon={<X size={15} />}
                /></Tooltip>}
            </header>

            {/* Content */}
            <div className="flex min-h-0 flex-1">
                {SHELL_PAGES.includes(config.name) && <NavRail />}
                <main className="flex min-w-0 flex-1 overflow-auto">
                    {children}
                </main>
            </div>
        </div>
    );
}