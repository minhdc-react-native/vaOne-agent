import { useState } from "react";
import { Globe, Plus, Trash2 } from "lucide-react";
import Button from "../components/Button";
import { showNotification } from "../lib/notification";
import { createChromeLauncher } from "../service/chromeLauncher";
import { dialog } from "../service/dialog.service";
import { webAppErrorText, webAppService } from "../service/webAppService";

interface AllowedOriginsProps {
    origins: string[];
    /** Các trang đang có tab kết nối. */
    connected: Set<string>;
    onChanged: () => void;
}

/** Danh sách trang web được phép kết nối với plugin: thêm, xóa. */
export function AllowedOrigins({ origins, connected, onChanged }: AllowedOriginsProps) {
    const [removing, setRemoving] = useState(false);

    const remove = async (origin: string) => {
        const confirmed = await dialog.question(
            `${origin} sẽ không in và đồng bộ qua plugin được nữa, tab đang mở cũng bị ngắt. File trên Desktop vẫn còn; muốn cho phép lại thì tạo file mới.`,
            "Xóa link được phép",
            { confirmText: "Xóa" },
        );
        if (!confirmed) return;
        setRemoving(true);
        try {
            await webAppService.removeOrigin(origin);
            showNotification({ type: "success", message: `Đã xóa ${origin}` });
        } catch (error) {
            showNotification({ type: "error", message: `Không xóa được: ${webAppErrorText(error)}` });
        } finally {
            setRemoving(false);
            onChanged();
        }
    };

    return (
        <section className="shrink-0 rounded-lg border border-border bg-white p-3">
            <div className="flex items-start gap-2">
                <div className="min-w-0 flex-1">
                    <h3 className="font-semibold">Link được phép kết nối</h3>
                    <p className="text-xs text-muted-foreground">
                        Thêm link sẽ tạo file mở web trên Desktop. Hãy mở web bằng file đó để kết nối được với plugin.
                    </p>
                </div>
                <Button
                    className="shrink-0"
                    icon={<Plus size={15} />}
                    onClick={async () => {
                        await createChromeLauncher();
                        onChanged();
                    }}
                >
                    Thêm link
                </Button>
            </div>
            {origins.length === 0 ? (
                <p className="py-3 text-center text-muted-foreground">Chưa có link nào</p>
            ) : (
                <ul className="mt-1 max-h-48 divide-y divide-border overflow-y-auto">
                    {origins.map((origin) => (
                        <li key={origin} className="flex items-center gap-2 py-1">
                            <Globe size={14} className="shrink-0 text-primary" />
                            <span className="min-w-0 flex-1 truncate" title={origin}>{origin}</span>
                            {connected.has(origin) && <span className="shrink-0 text-xs text-success">Đang kết nối</span>}
                            <Button
                                variant="ghost"
                                className="h-6 px-2"
                                icon={<Trash2 size={13} />}
                                disabled={removing}
                                aria-label={`Xóa ${origin}`}
                                onClick={() => remove(origin)}
                            >
                                Xóa
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
