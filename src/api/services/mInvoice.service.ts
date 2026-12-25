import { invoke } from "@tauri-apps/api/core";
interface IInfoLogin {
    taxCode: string;
    username: string;
    password: string;
}
interface ILoginRequest {
    token: string;
    id: string;
}
export const mInvoiceService = {
    async login(data: IInfoLogin) {
        const res: any = await invoke("http_post", {
            url: "https://qlhd.minvoice.com.vn/api/users/login",
            body: data
        });
        return res._id;
    },
    /** Xin token; lỗi thì throw. */
    async requestToken(data: IInfoLogin) {
        const id = await mInvoiceService.login(data);

        const res: any = await invoke("http_get", {
            url: "https://qlhd.minvoice.com.vn/api/users/api_tokens",
            params: {
                lazyLoadEvent: JSON.stringify({
                    first: 0,
                    rows: 20,
                    page: 0,
                    sortField: null,
                    sortOrder: null,
                    filters: {
                        tags: {
                            value: null,
                            matchMode: "in"
                        }
                    }
                })
            }
        });
        const token = Array.isArray(res.items)
            ? res.items.find((item: any) => item.user === id)?.token ?? null
            : null;

        return { token, id } as ILoginRequest;
    },
}