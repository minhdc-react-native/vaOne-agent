import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import appIcon from "../../src-tauri/icons/128x128.png";
import AppWindow, { hideWindow, IWindowConfig } from "../components/AppWindow";
import Button from "../components/Button";
import { useEscape } from "../hook/useEscape";
import { useSyncTasks } from "../hook/useSyncTasks";

const cancel = () => { void hideWindow(); };

export default function QuitPage() {
    const config: IWindowConfig = useMemo(() => ({ name: "quit" }), []);
    const tasks = useSyncTasks();
    const [quitting, setQuitting] = useState(false);
    useEscape(cancel, !quitting);

    const quit = () => {
        setQuitting(true);
        invoke("quit_app").catch((error) => {
            console.error("[quit]", error);
            setQuitting(false);
        });
    };

    return (
        <AppWindow title="vaOne Plugin" config={config}>
            <div className="flex w-full flex-col">
                <div className="flex flex-1 items-start gap-4 p-5">
                    <img src={appIcon} alt="" className="size-11 shrink-0" />
                    <div className="min-w-0 flex-1">
                        <h1 className="text-lg font-semibold">Thoát vaOne Plugin?</h1>
                        <p className="mt-1 text-base text-muted-foreground">
                            Trang web sẽ không in và đồng bộ hóa đơn được cho tới khi bạn mở lại ứng dụng.
                        </p>
                        {tasks.length > 0 && (
                            <p className="mt-2 text-base font-medium text-warning">
                                {tasks.length} tác vụ đồng bộ đang chạy sẽ bị dừng.
                            </p>
                        )}
                    </div>
                </div>
                <div className="flex shrink-0 justify-end gap-2 border-t border-border bg-background px-5 py-3">
                    <Button autoFocus variant="ghost" className="min-w-20 bg-white" disabled={quitting} onClick={cancel}>
                        Hủy
                    </Button>
                    <Button className="min-w-20" loading={quitting} onClick={quit}>
                        Thoát
                    </Button>
                </div>
            </div>
        </AppWindow>
    );
}
