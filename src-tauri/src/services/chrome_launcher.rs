//! Tạo file mở trình duyệt vào trang web `http://` cài riêng.
//!
//! Chrome chặn trang `http://` gọi plugin ở `127.0.0.1`. File tạo ra mở trình
//! duyệt bằng hồ sơ riêng và tắt kiểm tra đó, hồ sơ thường ngày không bị ảnh hưởng.
//! Safari, Firefox không có tùy chọn này nên file chỉ mở trang như bình thường.

use std::{
    fs,
    path::{Path, PathBuf},
};

use url::Url;

const LAUNCH: &str = "Contents/MacOS/launch";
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
    let mac = cfg!(target_os = "macos");
    let roots: Vec<PathBuf> = if mac {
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
    };
    find_browsers(&roots, mac)
}

fn find_browsers(roots: &[PathBuf], mac: bool) -> Vec<&'static Browser> {
    BROWSERS
        .iter()
        .filter(|browser| {
            roots.iter().any(|root| {
                if mac {
                    return root.join(format!("{}.app", browser.mac)).exists();
                }
                // Tách từng phần để test được cả trên Mac.
                browser.windows.is_some_and(|exe| {
                    exe.split('\\')
                        .fold(root.clone(), |path, part| path.join(part))
                        .exists()
                })
            })
        })
        .collect()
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
        // Địa chỉ được ghi thẳng vào file .bat và shell script nên phải chặn ký tự đặc biệt.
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

    fn windows_bat(&self, browser: &Browser) -> String {
        let Self { url, id, .. } = self;
        let Browser {
            id: profile, name, ..
        } = browser;
        let exe = browser.windows.unwrap_or_default();
        let options = if browser.chromium {
            format!(r#"--user-data-dir="%LocalAppData%\vaone-{profile}\{id}" {CHROMIUM_OPTIONS} "#)
        } else {
            String::new()
        };
        [
            "@echo off",
            "setlocal",
            &format!(r#"set "BROWSER=%ProgramFiles%\{exe}""#),
            &format!(r#"if not exist "%BROWSER%" set "BROWSER=%ProgramFiles(x86)%\{exe}""#),
            &format!(r#"if not exist "%BROWSER%" set "BROWSER=%LocalAppData%\{exe}""#),
            r#"if not exist "%BROWSER%" goto notfound"#,
            &format!(r#"start "" "%BROWSER%" {options}"{url}""#),
            "exit /b 0",
            ":notfound",
            &format!("echo Khong tim thay {name} tren may nay."),
            "pause",
            "exit /b 1",
            "",
        ]
        .join("\r\n")
    }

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

    /// Các file trong gói `.app`.
    fn mac_app(&self, browser: &Browser) -> [(&'static str, String); 2] {
        // Thiếu LSArchitecturePriority thì máy Apple Silicon đòi cài Rosetta.
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>launch</string>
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
            ("Contents/Info.plist", plist),
            (LAUNCH, self.mac_script(browser)),
        ]
    }
}

/// Ghi vào `dir` file chạy cho Mac (`.app`) hoặc Windows (`.bat`), trả về đường dẫn.
pub fn create(
    dir: &Path,
    app_name: &str,
    address: &WebAddress,
    browser: &Browser,
    mac: bool,
) -> Result<PathBuf, String> {
    let extension = if mac { "app" } else { "bat" };
    let path = dir.join(format!(
        "{app_name} {} ({}).{extension}",
        address.id, browser.name
    ));
    if mac {
        write_app(&path, address, browser)
    } else {
        fs::write(&path, address.windows_bat(browser))
    }
    .map_err(|e| format!("Không tạo được file {}: {e}", path.display()))?;
    Ok(path)
}

fn write_app(app: &Path, address: &WebAddress, browser: &Browser) -> std::io::Result<()> {
    fs::create_dir_all(app.join("Contents/MacOS"))?;
    for (path, content) in address.mac_app(browser) {
        fs::write(app.join(path), content)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(app.join(LAUNCH), fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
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
    fn creates_file_for_each_system_and_browser() {
        let dir = std::env::temp_dir().join(format!("vaone-launcher-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let address = WebAddress::parse("http://10.0.0.5:8089").unwrap();

        for browser in BROWSERS {
            let name = format!("vaShop 10.0.0.5-8089 ({})", browser.name);
            let app = dir.join(format!("{name}.app"));
            let bat = dir.join(format!("{name}.bat"));
            // Tạo lại lần hai phải ghi đè được.
            for _ in 0..2 {
                assert_eq!(
                    create(&dir, "vaShop", &address, browser, true).unwrap(),
                    app
                );
                assert_eq!(
                    create(&dir, "vaShop", &address, browser, false).unwrap(),
                    bat
                );
            }

            let script = fs::read_to_string(app.join(LAUNCH)).unwrap();
            let bat = fs::read_to_string(bat).unwrap();
            assert!(script.contains(browser.mac));
            assert!(bat.contains(browser.windows.unwrap_or_default()));
            for text in [&script, &bat] {
                assert!(text.contains("\"http://10.0.0.5:8089/\""));
                // Safari, Firefox không hiểu các tùy chọn này.
                for option in ["--user-data-dir", "--disable-features"] {
                    assert_eq!(text.contains(option), browser.chromium, "{text}");
                }
            }
            assert!(bat.is_ascii());
            assert_eq!(bat.matches('\n').count(), bat.matches("\r\n").count());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = fs::metadata(app.join(LAUNCH)).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o755);
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
