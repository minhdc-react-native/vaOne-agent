import { useLocation } from "react-router-dom";
import LoginTctPage from "./LoginTctPage";
import LoginMInvoicePage from "./LoginMInvoicePage";
import LoginSaveInvoicePage from "./LoginSaveInvoicePage";
import { useAppStore } from "../stores/app.store";
import LoginEmpty from "./LoginEmpty";

export default function LoginPage() {
    const login = useAppStore(s => s.login);
    const location = useLocation();
    const params = location.state || login;
    const source = params?.source;
    switch (source) {
        case "TCT": //TCT
            return <LoginTctPage params={params} />
        case "M-SMI": //M-SMI
            // key: yêu cầu mới từ web thì làm lại từ đầu, không giữ tham số cũ
            return <LoginMInvoicePage key={location.key} params={params} />
        case "SAVE-INVOICE": //Save-Invoice
            return <LoginSaveInvoicePage key={location.key} params={params} />
        default:
            return <LoginEmpty />
    }
}