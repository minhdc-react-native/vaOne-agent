pub fn get_window_size(id: &str) -> Option<(f64, f64)> {
    match id {
        // Các trang có thanh điều hướng dùng chung một kích thước.
        _ if is_shell_page(id) => Some((960.0, 640.0)),
        "splash" => Some((250.0, 100.0)),
        "report" => Some((1000.0, 800.0)),
        "loginTct" => Some((380.0, 540.0)),
        "getInvoiceTct" => Some((400.0, 540.0)),
        // Vừa khít SupplierLoginForm; đổi nội dung form thì đo lại chiều cao.
        "loginMInvoice" => Some((320.0, 307.0)),
        "loginSaveInvoice" => Some((320.0, 307.0)),
        "loginEmpty" => Some((250.0, 150.0)),
        "blank" => Some((10.0, 10.0)),
        "update" => Some((330.0, 120.0)),
        "quit" => Some((400.0, 220.0)),
        "progressTask" => Some((400.0, 430.0)),
        _ => None,
    }
}

/// Trang nằm trong cửa sổ chính (có thanh điều hướng bên trái).
pub fn is_shell_page(id: &str) -> bool {
    matches!(
        id,
        "dashboard" | "taxConfig" | "historyInvoice" | "webApps" | "supplierSync" | "settings"
    )
}
