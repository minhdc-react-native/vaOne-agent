import { useState } from "react";
import { Check } from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { BorderLabel } from "../components/BorderLabel";
import Input from "../components/Input";
import { showNotification } from "../lib/notification";
import { dialog } from "./dialog.service";
import type { TypeApp } from "./taxAccountService";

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

/** Gợi ý theo máy chủ của API; chưa có đường dẫn API thì người dùng tự gõ. */
function defaultWebUrl(urlApi: string, typeApp: TypeApp) {
    try {
        const { hostname } = new URL(/^https?:\/\//i.test(urlApi) ? urlApi : `http://${urlApi}`);
        return `http://${hostname}:${webPort(typeApp)}`;
    } catch {
        return "http://";
    }
}

interface FormValue {
    webUrl: string;
    browserId: string;
    appName: TypeApp;
}

const APPS: { id: TypeApp; name: string }[] = [
    { id: "vaOne", name: "vaOne" },
    { id: "vaShop", name: "vaShop" },
];

interface ChoiceProps<T extends string> {
    label: string;
    options: { id: T; name: string }[];
    initial: T;
    onChange: (id: T) => void;
}

function Choice<T extends string>({ label, options, initial, onChange }: ChoiceProps<T>) {
    const [current, setCurrent] = useState(initial);
    return (
        <div className="group relative">
            <BorderLabel>{label}</BorderLabel>
            <div className="flex min-h-8 flex-wrap gap-1 rounded-sm border border-border p-1">
                {options.map(({ id, name }) => (
                    <button
                        key={id}
                        type="button"
                        aria-pressed={current === id}
                        onClick={() => {
                            setCurrent(id);
                            onChange(id);
                        }}
                        className={`flex h-5.5 flex-1 cursor-pointer items-center justify-center gap-1.5
                            rounded px-2 font-medium transition-colors ${current === id
                                ? "bg-primary-soft text-primary"
                                : "text-muted-foreground hover:text-foreground"}`}
                    >
                        {current === id && <Check size={13} />}
                        {name}
                    </button>
                ))}
            </div>
        </div>
    );
}

/** Ghi thẳng vào `value` vì hộp thoại chỉ trả về đồng ý hay hủy. */
function LauncherForm({ value, browsers, chooseApp }: { value: FormValue; browsers: Browser[]; chooseApp: boolean }) {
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
            {chooseApp && (
                <Choice
                    label="Ứng dụng"
                    options={APPS}
                    initial={value.appName}
                    onChange={(id) => { value.appName = id; }}
                />
            )}
            <Choice
                label="Mở bằng trình duyệt"
                options={browsers}
                initial={value.browserId}
                onChange={(id) => {
                    value.browserId = id;
                    setBrowserId(id);
                }}
            />
            {selected && !selected.connects && (
                <p className="text-yellow-700">
                    Trang mở bằng {selected.name} có thể không kết nối được với plugin.
                    Nên chọn trình duyệt khác nếu máy có.
                </p>
            )}
        </div>
    );
}

/**
 * Hỏi địa chỉ trang web và trình duyệt rồi tạo trên Desktop file mở web cho hệ điều hành đang chạy.
 * Tạo xong thì link được phép kết nối. Không truyền `typeApp` thì hỏi thêm ứng dụng.
 */
export async function createChromeLauncher(urlApi = "", typeApp?: TypeApp) {
    const appName = typeApp ?? "vaOne";
    // Chưa có đường dẫn API thì không biết là máy chủ nào nên không nhớ địa chỉ.
    const key = urlApi.trim() && storageKey(urlApi.trim(), appName);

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
            webUrl: (key && localStorage.getItem(key)) || defaultWebUrl(urlApi.trim(), appName),
            browserId: browsers[0].id,
            appName,
        };
        const confirmed = await dialog.question(
            "Nhập địa chỉ bạn mở trên trình duyệt (thường khác cổng với đường dẫn API).",
            "Tạo file mở web trên Desktop",
            { confirmText: "Tạo file" },
            <LauncherForm value={value} browsers={browsers} chooseApp={!typeApp} />,
        );
        if (!confirmed) return;

        const file = await invoke<string>("create_chrome_launcher", { ...value });
        if (key) localStorage.setItem(key, value.webUrl.trim());
        showNotification({ type: "success", message: `Đã tạo trên Desktop: ${file}` });
    } catch (error) {
        showNotification({ type: "error", message: error instanceof Error ? error.message : String(error) });
    }
}
