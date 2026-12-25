import type { StatusType } from "../components/StatusBadge";

export const mapInvoiceType: Record<number, string> = {
    1: "Mua vào",
    2: "Bán ra",
    3: "Mua vào MTT",
    4: "Bán ra MTT"
}

export const mapInvoiceStatus: Record<number, string> = {
    1: "Hóa đơn mới",
    2: "Hóa đơn thay thế",
    3: "Hóa đơn điều chỉnh",
    4: "Hóa đơn đã bị thay thế",
    5: "Hóa đơn đã bị điều chỉnh"
}

export const mapInvoiceStyle: Record<number, StatusType> = {
    1: "pending",
    2: "warning",
    3: "progress",
    4: "draft",
    5: "draft"
}

export const mapStatus: Record<string, StatusType> = {
    pending: "pending",
    running: "continue",
    completed: "success",
    failed: "danger"
}

export const mapStatusLabel: Record<string, string> = {
    pending: "Chờ thực hiện",
    running: "Đang thực hiện",
    completed: "Hoàn thành",
    failed: "Lỗi"
}
