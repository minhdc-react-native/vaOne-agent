import { useCallback, useEffect, useState } from "react";
import Button from "../components/Button";
import Input from "../components/Input";
import Switch from "../components/Switch";
import { Divider } from "../components/Divider";
import { showNotification } from "../lib/notification";
import {
    syncSettingsService,
    type ISyncSettings,
    type ISyncSettingsView,
} from "../service/syncSettingsService";

type Key = Exclude<keyof ISyncSettings, "tax_auto_slowdown" | "keep_supplier_session">;
type Draft = Record<Key, string>;

interface Field {
    key: Key;
    label: string;
    hint: string;
    unit: string;
    /** Số đơn vị lưu trữ trong một đơn vị hiển thị (ms -> giây là 1000). */
    scale: number;
}

const REFRESH_MS = 10_000;

const GROUPS: { title: string; fields: Field[] }[] = [
    {
        title: "Lấy hóa đơn từ cơ quan thuế",
        fields: [
            {
                key: "tax_delay_ms", label: "Giãn cách giữa hai lần gọi", unit: "giây", scale: 1000,
                hint: "Đặt càng thấp càng dễ bị cơ quan thuế chặn tạm thời.",
            },
            {
                key: "tax_poll_secs", label: "Quét hóa đơn mới sau mỗi", unit: "giây", scale: 1,
                hint: "Tính từ lúc lượt quét trước kết thúc.",
            },
            {
                key: "tax_retry_secs", label: "Tải tiếp hóa đơn thiếu chi tiết sau", unit: "giây", scale: 1,
                hint: "Áp dụng khi vẫn còn hóa đơn chưa tải được chi tiết.",
            },
            {
                key: "tax_cooldown_secs", label: "Tạm dừng khi bị chặn", unit: "giây", scale: 1,
                hint: "Chỉ dừng mã số thuế bị báo gọi quá nhiều (lỗi 429).",
            },
        ],
    },
    {
        title: "Đẩy hóa đơn sang vaOne, vaShop",
        fields: [
            {
                key: "upload_batch_size", label: "Số hóa đơn tối đa mỗi lần đẩy", unit: "hóa đơn", scale: 1,
                hint: "Giảm xuống nếu ứng dụng web báo lỗi hoặc quá thời gian chờ.",
            },
            {
                key: "upload_delay_ms", label: "Nghỉ sau mỗi lần đẩy", unit: "giây", scale: 1000,
                hint: "Nghỉ lâu hơn thì mỗi lần đẩy gom được nhiều hóa đơn hơn.",
            },
            {
                key: "upload_retry_secs", label: "Đẩy tiếp hóa đơn còn lại sau", unit: "giây", scale: 1,
                hint: "Có hóa đơn mới tải về thì đẩy ngay, không chờ hết thời gian này.",
            },
            {
                key: "supplier_history_limit", label: "Số lượt lưu lịch sử đồng bộ", unit: "lượt", scale: 1,
                hint: "Đồng bộ từ M-Invoice và Save-Invoice.",
            },
        ],
    },
];

const FIELDS = GROUPS.flatMap((group) => group.fields);

const toDraft = (settings: ISyncSettings) =>
    Object.fromEntries(
        FIELDS.map(({ key, scale }) => [key, String(settings[key] / scale)])
    ) as Draft;

/** Giá trị lưu trữ, hoặc null nếu chuỗi nhập không hợp lệ. */
const parse = (field: Field, raw: string, view: ISyncSettingsView) => {
    if (!raw.trim()) return null;
    const value = Number(raw) * field.scale;
    // Sai số dấu phẩy động: 1.1 * 1000 = 1100.0000000000002
    const rounded = Math.round(value);
    if (!Number.isFinite(value) || Math.abs(value - rounded) > 1e-6) return null;
    if (rounded < view.min[field.key] || rounded > view.max[field.key]) return null;
    return rounded;
};

/** Cấu hình tốc độ gọi cơ quan thuế và đẩy hóa đơn sang ứng dụng web. */
export function SyncSettingsCard() {
    const [view, setView] = useState<ISyncSettingsView | null>(null);
    const [draft, setDraft] = useState<Draft | null>(null);
    const [autoSlowdown, setAutoSlowdown] = useState(true);
    const [keepSession, setKeepSession] = useState(false);
    const [error, setError] = useState("");
    const [saving, setSaving] = useState(false);

    const load = useCallback(async () => {
        setError("");
        try {
            const loaded = await syncSettingsService.get();
            setView(loaded);
            setDraft(toDraft(loaded.current));
            setAutoSlowdown(loaded.current.tax_auto_slowdown);
            setKeepSession(loaded.current.keep_supplier_session);
        } catch (err) {
            setError(`Không đọc được cấu hình đồng bộ: ${err}`);
        }
    }, []);

    useEffect(() => {
        load();
    }, [load]);

    // Chỉ cập nhật danh sách mã đang bị chậm, không đụng tới phần người dùng đang nhập.
    useEffect(() => {
        const timer = setInterval(async () => {
            const latest = await syncSettingsService.get().catch(() => null);
            if (!latest) return;
            setView((prev) => prev && { ...prev, slowed: latest.slowed });
        }, REFRESH_MS);
        return () => clearInterval(timer);
    }, []);

    if (!view || !draft) {
        return (
            <section className="col-span-2 rounded-lg border border-border bg-white p-4">
                {error ? (
                    <div className="flex items-center justify-between gap-2">
                        <span className="text-warning">{error}</span>
                        <Button variant="ghost" onClick={load}>Thử lại</Button>
                    </div>
                ) : "Đang tải..."}
            </section>
        );
    }

    const values = Object.fromEntries(
        FIELDS.map((field) => [field.key, parse(field, draft[field.key], view)])
    ) as Record<Key, number | null>;
    const invalid = FIELDS.some(({ key }) => values[key] === null);
    const changed = FIELDS.some(({ key }) => values[key] !== view.current[key])
        || autoSlowdown !== view.current.tax_auto_slowdown
        || keepSession !== view.current.keep_supplier_session;
    const isDefault = FIELDS.every(({ key }) => values[key] === view.defaults[key])
        && autoSlowdown === view.defaults.tax_auto_slowdown
        && keepSession === view.defaults.keep_supplier_session;

    const save = async () => {
        if (invalid) return;
        const settings = { ...values, tax_auto_slowdown: autoSlowdown, keep_supplier_session: keepSession } as ISyncSettings;
        setSaving(true);
        try {
            await syncSettingsService.save(settings);
            await load();
            showNotification({ type: "success", message: "Đã lưu và áp dụng cấu hình đồng bộ" });
        } catch (err) {
            showNotification({ type: "error", message: `Không lưu được cấu hình đồng bộ: ${err}` });
        } finally {
            setSaving(false);
        }
    };

    return (
        <section className="col-span-2 space-y-3 rounded-lg border border-border bg-white p-4">
            <h3 className="text-base font-semibold">Tốc độ đồng bộ</h3>
            {view.slowed.length > 0 && (
                <div className="max-h-24 overflow-y-auto rounded-md bg-warning-soft px-3 py-2 text-warning" role="status">
                    Vừa bị cơ quan thuế chặn nên đang gọi chậm lại:{" "}
                    {view.slowed.map((s) => `${s.tax_code} (${s.delay_ms / 1000} giây)`).join(", ")}.
                    Các mã số thuế khác vẫn chạy bình thường.
                </div>
            )}

            {/* Hai nhóm dùng chung hàng của lưới để các mục cùng dòng luôn ngang nhau. */}
            <div className="grid grid-cols-2 items-start gap-x-6 gap-y-3">
                {GROUPS.map((group, column) => (
                    <div key={group.title} className="contents">
                        <h4 className="font-semibold text-muted-foreground" style={{ gridColumn: column + 1, gridRow: 1 }}>{group.title}</h4>
                        {group.fields.map((field, row) => {
                            const { key, label, hint, unit, scale } = field;
                            const bad = values[key] === null;
                            const range = `${view.min[key] / scale} đến ${view.max[key] / scale} ${unit}`;
                            return (
                                <div key={key} className="flex items-start justify-between gap-3" style={{ gridColumn: column + 1, gridRow: row + 2 }}>
                                    <label htmlFor={key} className="min-w-0 flex-1">
                                        <span className="block text-sm font-medium">{label}</span>
                                        <span className={bad ? "text-xs text-red-500" : "text-xs text-muted-foreground"}>
                                            {bad ? `Nhập ${scale === 1 ? "số nguyên " : ""}từ ${range}.` : hint}
                                        </span>
                                    </label>
                                    <div className="flex shrink-0 items-center gap-1.5">
                                        <div className="w-20">
                                            <Input
                                                id={key}
                                                type="number"
                                                step={scale === 1 ? 1 : 0.5}
                                                min={view.min[key] / scale}
                                                max={view.max[key] / scale}
                                                aria-invalid={bad}
                                                classInput={bad ? "border-red-500" : undefined}
                                                value={draft[key]}
                                                disabled={saving}
                                                onChange={(e) => setDraft({ ...draft, [key]: e.target.value })}
                                            />
                                        </div>
                                        <span className="w-12 text-xs text-muted-foreground">{unit}</span>
                                    </div>
                                </div>
                            );
                        })}
                    </div>
                ))}
            </div>

            <Switch
                label="Tự giảm tốc khi bị chặn"
                description="Mã số thuế còn bị chặn thì nghỉ lâu dần (5, 10, 15... tối đa 60 phút) và gọi thưa hơn; gọi lại được thì trở về dần như ban đầu."
                checked={autoSlowdown}
                disabled={saving}
                onChange={setAutoSlowdown}
            />

            <Divider />
            <div className="flex items-center gap-2">
                <Switch
                    className="mr-auto"
                    label="Duy trì kết nối đồng bộ dữ liệu"
                    description="Mở ứng dụng thì tự đăng nhập lại nhà cung cấp hóa đơn."
                    checked={keepSession}
                    disabled={saving}
                    onChange={setKeepSession}
                />
                <Button
                    variant="ghost"
                    disabled={isDefault || saving}
                    onClick={() => {
                        setDraft(toDraft(view.defaults));
                        setAutoSlowdown(view.defaults.tax_auto_slowdown);
                        setKeepSession(view.defaults.keep_supplier_session);
                    }}
                >
                    Về mặc định
                </Button>
                <Button onClick={save} loading={saving} disabled={invalid || !changed}>
                    Lưu
                </Button>
            </div>
        </section>
    );
}
