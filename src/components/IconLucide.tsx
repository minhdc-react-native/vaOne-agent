import {
    CalendarDays,
    Check,
    ChevronDown,
    Circle,
    CircleCheckBig,
    Cog,
    Download,
    Loader,
    LogOut,
    Printer,
    Unplug,
    User,
    X,
} from "lucide-react";
import type { LucideIcon, LucideProps } from "lucide-react";

/**
 * Chỉ đăng ký các icon thực sự được dùng theo tên.
 * KHÔNG dùng `import * as Icons from "lucide-react"`: cách đó kéo toàn bộ
 * ~1.600 icon (~490KB) vào bundle khởi động và làm React mount chậm.
 * Cần icon mới thì import và thêm vào map này.
 */
const ICONS = {
    CalendarDays,
    Check,
    ChevronDown,
    Circle,
    CircleCheckBig,
    Cog,
    Download,
    Loader,
    LogOut,
    Printer,
    Unplug,
    User,
    X,
} satisfies Record<string, LucideIcon>;

export type IconName = keyof typeof ICONS;

export interface IconLucideProps extends LucideProps {
    name?: IconName;
}

export function IconLucide({
    name,
    ...props
}: IconLucideProps) {
    if (!name) {
        return null;
    }

    const Icon = ICONS[name];

    return Icon ? <Icon {...props} /> : null;
}
