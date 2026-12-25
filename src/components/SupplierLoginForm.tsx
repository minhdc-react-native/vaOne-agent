import { useState } from "react";
import AppWindow, { IWindowConfig } from "./AppWindow";
import Button from "./Button";
import Input from "./Input";
import Switch from "./Switch";

interface IProps {
    config: IWindowConfig;
    name: string;
    logo: string;
    taxCode: string;
    username: string;
    defaultPassword: string;
    onLogin: (password: string, remember: boolean) => Promise<void>;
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
        try {
            await onLogin(password, remember);
        } finally {
            setLoading(false);
        }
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
                    label="Mật khẩu"
                    aria-label="Mật khẩu"
                    password
                    autoFocus
                    value={password}
                    error={error}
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
