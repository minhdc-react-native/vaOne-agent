import { useMemo } from "react";
import { emit } from "@tauri-apps/api/event";
import AppWindow, { IWindowConfig } from "../components/AppWindow";
import { useSyncTasks } from "../hook/useSyncTasks";
import { ProgressTaskItem } from "../features/ProgressTaskItem";

export type InvoiceTask =
    | "download"
    | "complete_details"
    | "upload";

export type TaskStatus =
    | "running"
    | "completed"
    | "completed_with_errors"
    | "failed"
    | "cancelled";

export interface TaskProgress {
    tax_code: string;
    task: InvoiceTask;
    status: TaskStatus;
    completed: number;
    total: number | null;
    message: string;

    invoice_type: number;

    /** Một lô đẩy lên ứng dụng có thể gồm nhiều loại hóa đơn và nhiều ngày. */
    invoice_types?: number[];
    invoice_date?: string | null;
    invoice_date_to?: string | null;
    invoice_number?: number | null;
    invoice_serial?: string | null;

    success?: boolean | null;
    error?: string | null;
    current_invoice?: unknown | null;
}

interface ProgressTaskProps {
    className?: string;
}

export default function ProgressTask({
    className = "",
}: ProgressTaskProps) {

    const beforeClose = async () => {
        await emit('modal_closed');
    }

    const config: IWindowConfig = useMemo(() => { return { name: "progressTask" } }, [])

    return (
        <AppWindow title={"Theo dõi tiến trình đồng bộ dữ liệu"} icon="Loader" callBack={{ beforeClose }} config={config}>
            <ProgressTaskView className={className} />
        </AppWindow>
    );
}

export function ProgressTaskView({
    className = "",
}: ProgressTaskProps) {
    const tasks = useSyncTasks();

    return (
        <div className={`space-y-3 m-2 ${className}`}>
            {tasks.length === 0 && <NoTask />}
            {tasks.map((task) => <ProgressTaskItem key={`${task.tax_code}:${task.task}`} task={task} />)}
        </div>
    );
}

const NoTask = () => {
    return (
        <div className="flex min-h-60 flex-col items-center justify-center rounded-lg border border-dashed border-gray-300 bg-gray-50/70 px-6 text-center">
            <div className="mb-4 flex h-16 w-16 items-center justify-center rounded-full bg-gray-100">
                <svg
                    xmlns="http://www.w3.org/2000/svg"
                    width="30"
                    height="30"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="1.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    className="text-gray-400"
                >
                    <path d="M20 7v5h-5" />
                    <path d="M4 17v-5h5" />
                    <path d="M5.6 9a7 7 0 0 1 11.5-2L20 12" />
                    <path d="M18.4 15a7 7 0 0 1-11.5 2L4 12" />
                </svg>
            </div>

            <h3 className="text-sm font-semibold text-gray-700">
                Không có tiến trình đang chạy
            </h3>

            <p className="mt-1 max-w-75 text-xs leading-5 text-gray-500">
                Hiện tại không có tác vụ đồng bộ hóa đơn nào đang được thực hiện.
                Các tiến trình mới sẽ tự động hiển thị tại đây.
            </p>
        </div>
    );
}