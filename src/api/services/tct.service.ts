import axios from "axios";
import { getDelayRequest, getTokenTct } from "../../stores/app.store";
import { invoke } from "@tauri-apps/api/core";
import { dialog } from "../../service/dialog.service";

export function formatDate(
    dateStr?: string | null,
    includeTime = false,
): string {
    if (!dateStr) return "";

    // SQLite CURRENT_TIMESTAMP có dạng YYYY-MM-DD HH:mm:ss (UTC).
    // Chuyển thành ISO UTC để JavaScript parse đúng múi giờ.
    const normalized = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/.test(dateStr)
        ? dateStr.replace(" ", "T") + "Z"
        : dateStr;

    const date = new Date(normalized);
    if (isNaN(date.getTime())) return "";

    const options: Intl.DateTimeFormatOptions = {
        timeZone: "Asia/Ho_Chi_Minh",
        day: "2-digit",
        month: "2-digit",
        year: "numeric",
    };

    if (includeTime) {
        options.hour = "2-digit";
        options.minute = "2-digit";
        options.second = "2-digit";
        options.hourCycle = "h23";
    }

    return new Intl.DateTimeFormat("vi-VN", options).format(date);
}

interface IInfoLogin {
    username: string;
    password: string;
    ckey: string;
    cvalue: string;
}
interface ILoginRequest {
    token: string;
}
interface IFilterInvoice {
    fromDate: string;
    toDate: string;
}
/**
 * Trạng thái xử lý (ttxly) bắt buộc khi tra cứu hóa đơn mua vào. Mỗi lần gọi
 * chỉ lọc một trạng thái nên phải gọi lần lượt:
 * 5 - Đã cấp mã hóa đơn.
 * 6 - Cục thuế đã nhận không mã.
 * 8 - Cục thuế đã nhận hóa đơn có mã khởi tạo từ máy tính tiền.
 */
const PURCHASE_STATUSES = [5, 6, 8];

interface IDataPage {
    datas: any[];
    state: string;
    time: number;
    total: number;
}
// const data = await invoke("http_get", {
//     url: "https://abc.com/api",
//     token: null,
//     delay: null,
//     headers: null,
// });

// const data = await invoke("http_post", {
//     url: "https://abc.com/login",
//     body: {
//         username: "admin",
//         password: "123456",
//     },
//     token: null,
//     delay: 0,
//     headers: null,
// });

export const tctService = {
    async getCaptcha() {
        try {

            const res: any = await invoke("http_get", {
                url: "https://hoadondientu.gdt.gov.vn/api/captcha"
            });
            return {
                content: res.content,
                captcha: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(res.content)}`,
                key: res.key ?? ""
            }
        } catch (e) {
            await dialog.error("Không thể lấy mã Captcha!");
            return null;
        }
    },
    async login(data: IInfoLogin) {
        try {
            const res: any = await invoke("http_post", {
                url: "https://hoadondientu.gdt.gov.vn/api/security-taxpayer/authenticate",
                body: data
            });
            return res as ILoginRequest;
        } catch (e) {
            let errorMessage = "Đã xảy ra lỗi. hãy refresh lại mã captcha rồi thử lại!";
            if (axios.isAxiosError(e)) {
                errorMessage =
                    e.response?.data?.message ??
                    e.message;
            }
            await dialog.error(errorMessage);
            return null;
        }
    },
    async getInvoice(type: 1 | 2 | 3 | 4, filter: IFilterInvoice, isCancelled?: () => boolean) {
        /*
            1: Mua vào
            2: Bán ra
            3: Mua vào MTT
            4: Bán ra MTT
        */
        const sizePage = 50;
        let url = `https://hoadondientu.gdt.gov.vn/api/query/invoices/sold?sort=tdlap:desc&size=${sizePage}&search=tdlap=ge=${formatDate(filter.fromDate)}T00:00:00;tdlap=le=${formatDate(filter.toDate)}T23:59:59`;
        switch (type) {
            case 1:
            case 3: {
                url = `https://hoadondientu.gdt.gov.vn/api/query/invoices/purchase?sort=tdlap:desc&size=${sizePage}&search=tdlap=ge=${formatDate(filter.fromDate)}T00:00:00;tdlap=le=${formatDate(filter.toDate)}T23:59:59`;
                const result: any[] = [];
                for (const status of PURCHASE_STATUSES) {
                    if (isCancelled?.()) break;
                    if (status !== PURCHASE_STATUSES[0]) await sleep();
                    result.push(...await fetchAll(`${url};ttxly==${status}`, isCancelled));
                }
                return result;
            }
            case 2:
            case 4:
                url = `https://hoadondientu.gdt.gov.vn/api/query/invoices/sold?sort=tdlap:desc&size=${sizePage}&search=tdlap=ge=${formatDate(filter.fromDate)}T00:00:00;tdlap=le=${formatDate(filter.toDate)}T23:59:59`;
                break;
        }
        return await fetchAll(url, isCancelled);
    },
    async getInvoiceDetail(
        datas: any[],
        callBack: (numInvoice: number, currentInvoice: any, isError?: boolean) => void,
        isCancelled?: () => boolean
    ) {
        const token = getTokenTct();
        const delay = getDelayRequest();
        const result: any[] = [];
        for (let i = 0; i < datas.length; i++) {
            if (isCancelled?.()) {
                console.log("Cancelled");
                break;
            }
            try {
                callBack(i + 1, datas[i]);

                const { nbmst, khhdon, shdon, khmshdon } = datas[i];

                const url = `https://hoadondientu.gdt.gov.vn/api/query/invoices/detail?nbmst=${nbmst}&khhdon=${khhdon}&shdon=${shdon}&khmshdon=${khmshdon}`;

                console.log("call:", i, url);

                const res = await invoke("http_get", {
                    url,
                    token,
                    delay
                });

                console.log("response:", i, res);

                result.push(...(Array.isArray(res) ? res : [res]));

            } catch (err) {
                console.error("FAILED INDEX:", i, err);
                callBack(i + 1, datas[i], true);
                continue; // 👈 quan trọng: không dừng loop
            }
        }
        return result;
    }
}
export const sleep = (ms?: number) => new Promise(resolve => {
    const fixMs = ms || getDelayRequest();
    setTimeout(resolve, fixMs)
});

async function fetchAll(url: string, isCancelled?: () => boolean) {
    const token = getTokenTct();
    const delay = getDelayRequest();
    const result: any[] = [];
    let hasMore = true;
    let fixUrl = url;
    while (hasMore) {
        if (isCancelled?.()) {
            console.log("Cancelled");
            break;
        }

        const res: any = await invoke("http_get", {
            url: fixUrl,
            token,
            delay
        });

        result.push(...res.datas);
        hasMore = res.state !== null;
        fixUrl = `${url}&state=${res.state}`;
        if (hasMore) {
            await sleep();
        }
    }
    return result;
}