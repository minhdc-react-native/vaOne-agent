//! Tạo file mở trình duyệt vào trang web `http://` cài riêng.
//!
//! Chrome chặn trang `http://` gọi plugin ở `127.0.0.1`. File tạo ra mở trình
//! duyệt bằng hồ sơ riêng và tắt kiểm tra đó, hồ sơ thường ngày không bị ảnh hưởng.
//! Safari, Firefox không có tùy chọn này nên file chỉ mở trang như bình thường.
//!
//! Mac dùng gói `.app`, Windows dùng shortcut `.lnk` (file `.bat` không đặt được
//! icon và hiện cửa sổ đen khi mở). Mỗi sản phẩm một icon, tạo bằng
//! `resources/web-launcher/build-icons.py`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use url::Url;

#[cfg(not(windows))]
const LAUNCH: &str = "Contents/MacOS/launch";
#[cfg(not(windows))]
macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!("../../resources/web-launcher/", $name, ".icns"))
    };
}
#[cfg(windows)]
macro_rules! icon {
    ($name:literal) => {
        include_bytes!(concat!("../../resources/web-launcher/", $name, ".ico"))
    };
}
const CHROMIUM_OPTIONS: &str = "--no-first-run --disable-features=LocalNetworkAccessChecks";

#[derive(Debug, PartialEq)]
pub struct Browser {
    /// Dùng đặt tên thư mục hồ sơ: hai trình duyệt không được dùng chung hồ sơ.
    pub id: &'static str,
    pub name: &'static str,
    /// Tên ứng dụng trên Mac, không có đuôi `.app`.
    mac: &'static str,
    /// Đường dẫn trên Windows, tính từ Program Files hoặc LocalAppData.
    windows: Option<&'static str>,
    /// Nhân Chromium: tắt được kiểm tra chặn kết nối tới plugin.
    pub chromium: bool,
}

/// Theo thứ tự ưu tiên.
const BROWSERS: &[Browser] = &[
    Browser {
        id: "chrome",
        name: "Chrome",
        mac: "Google Chrome",
        windows: Some(r"Google\Chrome\Application\chrome.exe"),
        chromium: true,
    },
    Browser {
        id: "edge",
        name: "Edge",
        mac: "Microsoft Edge",
        windows: Some(r"Microsoft\Edge\Application\msedge.exe"),
        chromium: true,
    },
    Browser {
        id: "coccoc",
        name: "CocCoc",
        mac: "CocCoc",
        windows: Some(r"CocCoc\Browser\Application\browser.exe"),
        chromium: true,
    },
    Browser {
        id: "brave",
        name: "Brave",
        mac: "Brave Browser",
        windows: Some(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
        chromium: true,
    },
    Browser {
        id: "vivaldi",
        name: "Vivaldi",
        mac: "Vivaldi",
        windows: Some(r"Vivaldi\Application\vivaldi.exe"),
        chromium: true,
    },
    Browser {
        id: "firefox",
        name: "Firefox",
        mac: "Firefox",
        windows: Some(r"Mozilla Firefox\firefox.exe"),
        chromium: false,
    },
    Browser {
        id: "safari",
        name: "Safari",
        mac: "Safari",
        windows: None,
        chromium: false,
    },
];

/// Các trình duyệt dùng được đang cài trên máy, Chrome đứng đầu nếu có.
pub fn installed_browsers() -> Vec<&'static Browser> {
    find_browsers(&install_roots(), cfg!(target_os = "macos"))
}

/// Các thư mục có thể cài trình duyệt.
fn install_roots() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        let home = dirs::home_dir().map(|home| home.join("Applications"));
        home.into_iter()
            .chain([PathBuf::from("/Applications")])
            .collect()
    } else {
        ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .collect()
    }
}

fn find_browsers(roots: &[PathBuf], mac: bool) -> Vec<&'static Browser> {
    BROWSERS
        .iter()
        .filter(|browser| browser.find(roots, mac).is_some())
        .collect()
}

impl Browser {
    /// Đường dẫn trình duyệt đang cài trong các thư mục `roots`.
    fn find(&self, roots: &[PathBuf], mac: bool) -> Option<PathBuf> {
        roots
            .iter()
            .filter_map(|root| {
                if mac {
                    return Some(root.join(format!("{}.app", self.mac)));
                }
                // Tách từng phần để test được cả trên Mac.
                self.windows.map(|exe| {
                    exe.split('\\')
                        .fold(root.clone(), |path, part| path.join(part))
                })
            })
            .find(|path| path.exists())
    }
}

/// Địa chỉ trang web đã kiểm tra: chỉ gồm ký tự an toàn khi đặt vào lệnh.
#[derive(Debug)]
pub struct WebAddress {
    url: String,
    pub origin: String,
    /// Ví dụ `192.168.1.10-8089`, dùng đặt tên file và hồ sơ Chrome.
    id: String,
}

impl WebAddress {
    pub fn parse(input: &str) -> Result<Self, String> {
        let invalid =
            || "Địa chỉ trang web không hợp lệ, ví dụ: http://192.168.1.123:8089".to_string();
        let url = Url::parse(input.trim()).map_err(|_| invalid())?;
        let host = url.host_str().ok_or_else(invalid)?;
        // Địa chỉ được ghi thẳng vào shell script và tham số shortcut nên phải chặn ký tự đặc biệt.
        let safe = |text: &str, extra: &str| {
            text.chars()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
        };
        if url.scheme() != "http"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !safe(host, ".-")
            || !safe(url.path(), "/._-")
        {
            return Err(invalid());
        }
        let id = match url.port() {
            Some(port) => format!("{host}-{port}"),
            None => host.to_string(),
        };
        Ok(Self {
            origin: url.origin().ascii_serialization(),
            id,
            url: url.to_string(),
        })
    }

    /// Tham số của shortcut Windows. `local_data` là thư mục LocalAppData.
    #[cfg(any(windows, test))]
    fn windows_arguments(&self, browser: &Browser, local_data: &str) -> String {
        let Self { url, id, .. } = self;
        if !browser.chromium {
            return format!(r#""{url}""#);
        }
        let profile = browser.id;
        format!(r#"--user-data-dir="{local_data}\vaone-{profile}\{id}" {CHROMIUM_OPTIONS} "{url}""#)
    }

    #[cfg(not(windows))]
    fn mac_script(&self, browser: &Browser) -> String {
        let Self { url, id, .. } = self;
        let Browser {
            id: profile,
            name,
            mac: app,
            ..
        } = browser;
        let command = if browser.chromium {
            format!(
                r#"open -na "{app}" --args --user-data-dir="$HOME/Library/Application Support/vaone-{profile}/{id}" {CHROMIUM_OPTIONS} "{url}""#
            )
        } else {
            format!(r#"open -a "{app}" "{url}""#)
        };
        format!(
            r#"#!/bin/sh
{command} ||
    osascript -e 'display alert "Không tìm thấy {name} trên máy này."'
"#
        )
    }

    #[cfg(not(windows))]
    /// Các file trong gói `.app`.
    fn mac_app(&self, browser: &Browser, icon: &[u8]) -> [(&'static str, Vec<u8>); 3] {
        // Thiếu LSArchitecturePriority thì máy Apple Silicon đòi cài Rosetta.
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>launch</string>
    <key>CFBundleIconFile</key><string>web</string>
    <key>CFBundleIdentifier</key><string>com.congtyvacom.vaone-{}.{}</string>
    <key>CFBundleName</key><string>vaOne Web</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSArchitecturePriority</key><array><string>arm64</string><string>x86_64</string></array>
</dict>
</plist>
"#,
            browser.id, self.id
        );
        [
            ("Contents/Info.plist", plist.into_bytes()),
            ("Contents/Resources/web.icns", icon.to_vec()),
            (LAUNCH, self.mac_script(browser).into_bytes()),
        ]
    }
}

/// Tên và nội dung icon của sản phẩm; sản phẩm chưa có icon riêng dùng logo VACOM.
fn product_icon(app_name: &str) -> (&'static str, &'static [u8]) {
    match app_name {
        "vaOne" => ("vaone", icon!("vaone")),
        "vaShop" => ("vashop", icon!("vashop")),
        _ => ("vacom", icon!("vacom")),
    }
}

/// Ghi vào `dir` file chạy cho hệ điều hành đang dùng: `.app` trên Mac,
/// `.lnk` trên Windows. Trả về đường dẫn.
pub fn create(
    dir: &Path,
    app_name: &str,
    address: &WebAddress,
    browser: &Browser,
) -> Result<PathBuf, String> {
    let name = format!("{app_name} {} ({})", address.id, browser.name);
    #[cfg(windows)]
    let (path, result) = {
        let path = dir.join(format!("{name}.lnk"));
        let result = write_shortcut(&path, app_name, address, browser);
        if result.is_ok() {
            // Bản cũ tạo file .bat cùng tên, để lại thì Desktop có hai icon.
            let _ = fs::remove_file(dir.join(format!("{name}.bat")));
        }
        (path, result)
    };
    #[cfg(not(windows))]
    let (path, result) = {
        let path = dir.join(format!("{name}.app"));
        let result = write_app(&path, app_name, address, browser);
        (path, result)
    };
    result.map_err(|e| format!("Không tạo được file {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(windows)]
fn write_shortcut(
    path: &Path,
    app_name: &str,
    address: &WebAddress,
    browser: &Browser,
) -> Result<(), String> {
    let exe = browser
        .find(&install_roots(), false)
        .ok_or_else(|| format!("không tìm thấy {}", browser.name))?;
    let local_data = dirs::data_local_dir().ok_or("không tìm thấy thư mục LocalAppData")?;

    // Shortcut chỉ trỏ tới file icon nên icon phải nằm ở chỗ cố định trên máy.
    let icon_dir = local_data.join("vaone-web");
    // Mỗi sản phẩm một tên file: Windows nhớ icon theo đường dẫn.
    let (icon_name, icon_data) = product_icon(app_name);
    let icon = icon_dir.join(format!("{icon_name}.ico"));
    fs::create_dir_all(&icon_dir)
        .and_then(|()| fs::write(&icon, icon_data))
        .map_err(|e| e.to_string())?;

    let arguments = address.windows_arguments(browser, &local_data.to_string_lossy());
    save_shortcut(path, &exe, &arguments, &icon).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn save_shortcut(
    path: &Path,
    exe: &Path,
    arguments: &str,
    icon: &Path,
) -> windows::core::Result<()> {
    use windows::{
        core::{Interface, HSTRING},
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            UI::Shell::{IShellLinkW, ShellLink},
        },
    };

    // SAFETY: các chuỗi HSTRING sống hết lời gọi; đối tượng COM được giải phóng
    // trong closure, trước CoUninitialize.
    unsafe {
        // Lỗi ở đây nghĩa là luồng đã khởi tạo COM kiểu khác, vẫn dùng được.
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe))?;
            link.SetArguments(&HSTRING::from(arguments))?;
            link.SetIconLocation(&HSTRING::from(icon), 0)?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(path), true)
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
fn write_app(
    app: &Path,
    app_name: &str,
    address: &WebAddress,
    browser: &Browser,
) -> std::io::Result<()> {
    fs::create_dir_all(app.join("Contents/MacOS"))?;
    fs::create_dir_all(app.join("Contents/Resources"))?;
    for (path, content) in address.mac_app(browser, product_icon(app_name).1) {
        fs::write(app.join(path), content)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(app.join(LAUNCH), fs::Permissions::from_mode(0o755))?;
    }
    // Ghi đè gói cũ thì Finder chỉ đọc lại icon khi ngày sửa của gói thay đổi.
    fs::File::open(app)?.set_modified(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_plain_http_addresses() {
        let address = WebAddress::parse(" http://118.71.49.147:8089/ ").unwrap();
        assert_eq!(address.origin, "http://118.71.49.147:8089");
        assert_eq!(address.id, "118.71.49.147-8089");
        assert!(WebAddress::parse("http://shop.local/web").is_ok());

        for bad in [
            "",
            "118.71.49.147:8089",
            "https://web.vashop.vn",
            "file:///etc/passwd",
            "http://user:pass@shop.local",
            "http://a&calc.exe",
            "http://a$(id)",
            "http://a`id`",
            "http://shop.local/a&calc",
            "http://shop.local/%PATH%",
            "http://shop.local/$(id)",
            "http://shop.local/?a=1&calc",
            "http://shop.local/#a",
            "http://[::1]:8089",
        ] {
            assert!(WebAddress::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn finds_installed_browsers_chrome_first() {
        let dir = std::env::temp_dir().join(format!("vaone-browsers-{}", uuid::Uuid::new_v4()));
        let roots = [dir.join("a"), dir.join("b")];
        assert!(find_browsers(&roots, true).is_empty());

        fs::create_dir_all(roots[0].join("Microsoft Edge.app")).unwrap();
        fs::create_dir_all(roots[1].join("Google Chrome.app")).unwrap();
        fs::create_dir_all(roots[1].join("Safari.app")).unwrap();
        fs::create_dir_all(roots[1].join("CocCoc/Browser/Application/browser.exe")).unwrap();
        let ids = |mac| -> Vec<_> { find_browsers(&roots, mac).iter().map(|b| b.id).collect() };
        assert_eq!(ids(true), ["chrome", "edge", "safari"]);
        assert_eq!(ids(false), ["coccoc"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn windows_shortcut_opens_page_with_right_options() {
        let address = WebAddress::parse("http://10.0.0.5:8089").unwrap();
        for browser in BROWSERS {
            let arguments = address.windows_arguments(browser, r"C:\Users\Kế Toán\AppData\Local");
            assert!(arguments.ends_with("\"http://10.0.0.5:8089/\""));
            assert_options(&arguments, browser);
            if browser.chromium {
                // Đổi đường dẫn hồ sơ là người dùng phải đăng nhập lại.
                assert!(arguments.contains(&format!(
                    r#"--user-data-dir="C:\Users\Kế Toán\AppData\Local\vaone-{}\10.0.0.5-8089""#,
                    browser.id
                )));
            }
        }
    }

    #[test]
    fn each_product_has_its_own_icon() {
        let icons = ["vaOne", "vaShop", "vaOnline"].map(product_icon);
        assert_eq!(icons.map(|(name, _)| name), ["vaone", "vashop", "vacom"]);
        assert_ne!(icons[0].1, icons[1].1);
        assert_ne!(icons[1].1, icons[2].1);
    }

    /// Safari, Firefox không hiểu các tùy chọn này.
    fn assert_options(text: &str, browser: &Browser) {
        for option in ["--user-data-dir", "--disable-features"] {
            assert_eq!(text.contains(option), browser.chromium, "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn saves_windows_shortcut() {
        let dir = std::env::temp_dir().join(format!("vaone-launcher-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let link = dir.join("vaShop.lnk");
        // Tạo lại lần hai phải ghi đè được.
        for _ in 0..2 {
            let exe = Path::new(r"C:\Windows\explorer.exe");
            save_shortcut(&link, exe, "\"http://10.0.0.5:8089/\"", exe).unwrap();
            assert!(link.exists());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn creates_mac_app_for_each_browser() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("vaone-launcher-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let address = WebAddress::parse("http://10.0.0.5:8089").unwrap();

        for browser in BROWSERS {
            let app = dir.join(format!("vaShop 10.0.0.5-8089 ({}).app", browser.name));
            // Tạo lại lần hai phải ghi đè được.
            for _ in 0..2 {
                assert_eq!(create(&dir, "vaShop", &address, browser).unwrap(), app);
            }

            let script = fs::read_to_string(app.join(LAUNCH)).unwrap();
            assert!(script.contains(browser.mac));
            assert!(script.contains("\"http://10.0.0.5:8089/\""));
            assert_options(&script, browser);
            let mode = fs::metadata(app.join(LAUNCH)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);

            let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
            assert!(plist.contains("<key>CFBundleIconFile</key><string>web</string>"));
            assert_eq!(
                fs::read(app.join("Contents/Resources/web.icns")).unwrap(),
                product_icon("vaShop").1
            );
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
