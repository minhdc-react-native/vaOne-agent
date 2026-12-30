import { useState } from "react";
import { Check } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { BorderLabel } from "../components/BorderLabel";
import Input from "../components/Input";
import { showNotification } from "../lib/notification";
import { dialog } from "./dialog.service";
import type { TypeApp } from "./taxAccountService";

interface ChromeLauncher {
    file: string;
    /** false: chưa có tài khoản nào lưu đường dẫn API này nên web chỉ in được, chưa đồng bộ hóa đơn. */
    originAllowed: boolean;
}

interface Browser {
    id: string;
    name: string;
    /** false: chưa chắc trang mở bằng trình duyệt này kết nối được plugin. */
    connects: boolean;
}

/**
 * Địa chỉ trang web đã nhập lần trước, nhớ theo từng địa chỉ API.
 * vaOne dùng khóa riêng: bản cũ gợi ý và ghi nhớ nhầm cổng của vaShop.
 */
const storageKey = (urlApi: string, typeApp: TypeApp) =>
    `chromeLauncherWebUrl:${typeApp === "vaOne" ? "vaOne:" : ""}${urlApi}`;

/** Cổng thường dùng của trang web cài riêng, cùng máy chủ với API. */
const webPort = (typeApp: TypeApp) => (typeApp === "vaOne" ? 8090 : 8089);

function defaultWebUrl(urlApi: string, typeApp: TypeApp) {
    try {
        return `http://${new URL(urlApi).hostname}:${webPort(typeApp)}`;
    } catch {
        return "http://";
    }
}

interface FormValue {
    webUrl: string;
    browserId: string;
}

/** Ghi thẳng vào `value` vì hộp thoại chỉ trả về đồng ý hay hủy. */
function LauncherForm({ value, browsers }: { value: FormValue; browsers: Browser[] }) {
    const [browserId, setBrowserId] = useState(value.browserId);
    const selected = browsers.find((b) => b.id === browserId);
    return (
        <div className="flex flex-col gap-4 pt-2 text-xs">
            <Input
                label="Địa chỉ trang web"
                labelPosition="border"
                sizeInput="xs"
                placeholder="ví dụ: http://192.168.1.123:8089"
                defaultValue={value.webUrl}
                onChange={(e) => { value.webUrl = e.target.value; }}
            />
            <div className="group relative">
                <BorderLabel>Mở bằng trình duyệt</BorderLabel>
                <div className="flex min-h-8 flex-wrap gap-1 rounded-sm border border-border p-1">
                    {browsers.map(({ id, name }) => (
                        <button
                            key={id}
                            type="button"
                            aria-pressed={browserId === id}
                            onClick={() => {
                                value.browserId = id;
                                setBrowserId(id);
                            }}
                            className={`flex h-5.5 flex-1 cursor-pointer items-center justify-center gap-1.5
                                rounded px-2 font-medium transition-colors ${browserId === id
                                    ? "bg-primary-soft text-primary"
                                    : "text-muted-foreground hover:text-foreground"}`}
                        >
                            {browserId === id && <Check size={13} />}
                            {name}
                        </button>
                    ))}
                </div>
            </div>
            {selected && !selected.connects && (
                <p className="text-yellow-700">
                    Trang mở bằng {selected.name} có thể không kết nối được với plugin.
                    Nên chọn trình duyệt khác nếu máy có.
                </p>
            )}
        </div>
    );
}

/** Hỏi địa chỉ trang web và trình duyệt rồi tạo trên Desktop file mở web cho hệ điều hành đang chạy. */
export async function createChromeLauncher(urlApi: string, typeApp: TypeApp) {
    const key = storageKey(urlApi.trim(), typeApp);

    try {
        const browsers = await invoke<Browser[]>("get_launcher_browsers");
        if (browsers.length === 0) {
            showNotification({
                type: "warning",
                message: "Máy chưa có trình duyệt phù hợp. Vui lòng cài Google Chrome rồi thử lại.",
            });
            return;
        }

        const value: FormValue = {
            webUrl: localStorage.getItem(key) ?? defaultWebUrl(urlApi.trim(), typeApp),
            browserId: browsers[0].id,
        };
        const confirmed = await dialog.question(
            "Nhập địa chỉ bạn mở trên trình duyệt (thường khác cổng với đường dẫn API).",
            "Tạo file mở web trên Desktop",
            { confirmText: "Tạo file" },
            <LauncherForm value={value} browsers={browsers} />,
        );
        if (!confirmed) return;

        const { file, originAllowed } = await invoke<ChromeLauncher>("create_chrome_launcher", {
            ...value,
            urlApi,
            appName: typeApp,
        });
        localStorage.setItem(key, value.webUrl.trim());
        showNotification({ type: "success", message: `Đã tạo trên Desktop: ${file}` });
        if (!originAllowed) showNotification({
            type: "info",
            message: "Trang web đã in được qua plugin. Nếu muốn đồng bộ hóa đơn thì cần lưu thêm tài khoản với đường dẫn API này.",
            duration: 15000,
        });
    } catch (error) {
        showNotification({ type: "error", message: error instanceof Error ? error.message : String(error) });
    }
}
