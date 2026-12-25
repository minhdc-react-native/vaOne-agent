import { useState } from "react";
import AppWindow, { IWindowConfig } from "./AppWindow";
import Button from "./Button";
import Input from "./Input";
import Switch from "./Switch";
import { dialog } from "../service/dialog.service";
import { supplierLoginError } from "../service/supplierLogin";

interface IProps {
    config: IWindowConfig;
    name: string;
    logo: string;
    taxCode: string;
    username: string;
    defaultPassword: string;
    /** Trả về câu báo lỗi nếu tài khoản không dùng được; lỗi gọi máy chủ thì throw. */
    onLogin: (password: string, remember: boolean) => Promise<string | void>;
}

/** Cửa sổ đăng nhập nhà cung cấp hóa đơn; tên đăng nhập do web khai báo. */
export default function SupplierLoginForm({ config, name, logo, taxCode, username, defaultPassword, onLogin }: IProps) {
    const [password, setPassword] = useState(defaultPassword);
    const [remember, setRemember] = useState(true);
    const [error, setError] = useState("");
    const [loading, setLoading] = useState(false);

    const handleSubmit = async (e: React.FormEvent) => {
        e.preventDefault();
        if (loading) return;
        if (!password) {
            setError("Nhập mật khẩu");
            return;
        }
        setLoading(true);
        let failure: string | void;
        try {
            failure = await onLogin(password, remember);
        } catch (e) {
            failure = supplierLoginError(e);
        } finally {
            setLoading(false);
        }
        // Mở sau khi nút ngừng quay, không chờ người dùng đóng hộp thoại.
        if (failure) void dialog.error(failure, "Lỗi đăng nhập");
    };

    return (
        <AppWindow title="Đăng nhập nhà cung cấp" icon="User" config={config}>
            <form onSubmit={handleSubmit} className="flex w-full flex-col gap-3 p-4">
                <div className="flex items-center gap-3">
                    <img src={logo} alt="" className="h-12 w-20 shrink-0 object-contain" />
                    <div className="min-w-0">
                        <div className="text-sm font-semibold text-gray-900">{name}</div>
                        <div className="text-xs text-gray-600">Mã số thuế: <span className="font-medium text-gray-900">{taxCode}</span></div>
                    </div>
                </div>
                <Input label="Tên đăng nhập" aria-label="Tên đăng nhập" value={username} readOnly classInput="bg-gray-50" />
                <Input
                    // Lỗi nằm cùng dòng với nhãn để cửa sổ không phải chừa chỗ bên dưới.
                    label={<>Mật khẩu{error && <span role="alert" className="ml-auto text-xs font-normal text-red-500">{error}</span>}</>}
                    aria-label="Mật khẩu"
                    password
                    autoFocus
                    value={password}
                    classInput={error ? "border-red-500" : undefined}
                    onChange={(e) => {
                        setPassword(e.target.value);
                        setError("");
                    }}
                />
                <Switch label="Lưu mật khẩu" checked={remember} onChange={setRemember} />
                <Button type="submit" className="w-full shrink-0" loading={loading}>Đăng nhập</Button>
            </form>
        </AppWindow>
    );
}
