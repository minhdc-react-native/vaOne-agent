use super::*;
use vaone_tax_sync::worker::WebUploader;

const TAX: &str = "0101234567";

struct Fixture {
    dir: std::path::PathBuf,
    session: Session,
    rx: mpsc::UnboundedReceiver<String>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn key(id: &str) -> Value {
    json!({ "invoiceType": 1, "invoiceKey": id })
}

fn fixture(auto_sync: bool) -> Fixture {
    let dir = std::env::temp_dir().join(format!("vaone-hub-{}", uuid::Uuid::new_v4()));
    let db = Database::new(dir.join("test.sqlite3")).unwrap();
    db.connect()
        .unwrap()
        .execute(
            "INSERT INTO tax_accounts (tax_code, username, password_key, start_date, auto_sync, type_app, access_code)
             VALUES (?1, 'u', 'k', '2026-12-01', ?2, 'vaShop', 'shop01')",
            (TAX, auto_sync),
        )
        .unwrap();
    let invoices = InvoiceDatabaseManager::new(dir.join("invoices"));
    let store = invoices.get(TAX).unwrap();
    store.ensure_sync_day(TAX, 1, "2026-12-20").unwrap();
    for id in ["a", "b", "c"] {
        store
            .connect()
            .unwrap()
            .execute(
                "INSERT INTO sync_invoices (tax_code, invoice_type, invoice_key, invoice_date, summary_json)
                 VALUES (?1, 1, ?2, '2026-12-20', x'00')",
                (TAX, id),
            )
            .unwrap();
        // "c" chưa tải xong chi tiết nên chưa được giao cho web.
        if id != "c" {
            store
                .save_invoice_detail(TAX, 1, id, &Some(json!({ "shdon": 1 })), &None)
                .unwrap();
        }
    }
    let hub = Arc::new(WebSyncHub::default());
    let (tx, rx) = mpsc::unbounded_channel();
    let session = Session {
        client_id: hub.connect(TAX, "SHOP01", "https://web.vashop.vn", tx),
        tax_code: TAX.into(),
        store_code: "SHOP01".into(),
        db,
        invoices,
        hub,
    };
    Fixture { dir, session, rx }
}

#[test]
fn only_known_web_origins_may_connect() {
    assert!(origin_allowed("https://web.vashop.vn"));
    for origin in [
        "http://web.vashop.vn",
        "https://web.vashop.vn.evil.com",
        "https://evil.com",
        "null",
    ] {
        assert!(!origin_allowed(origin), "{origin}");
    }
}

#[test]
fn manual_sync_pulls_then_marks() {
    let f = fixture(false);
    let s = &f.session;
    let stats = s.handle("getStats", Value::Null).unwrap();
    assert_eq!((&stats["total"], &stats["unsynced"]), (&json!(3), &json!(2)));
    assert_eq!(stats["byType"][0]["unsynced"], 2);

    let list = s
        .handle("listUnsynced", json!({ "invoiceType": 1, "page": 1, "pageSize": 1 }))
        .unwrap();
    assert_eq!((list["items"].as_array().unwrap().len(), &list["total"]), (1, &json!(2)));
    let none = s.handle("listUnsyncedKeys", json!({ "fromDate": "2026-12-21" })).unwrap();
    assert_eq!(none["keys"], json!([]));

    let pulled = s
        .handle("pullInvoices", json!({ "keys": [key("a"), key("b"), key("c")] }))
        .unwrap();
    assert_eq!(pulled["keys"], json!([key("a"), key("b")]));
    assert_eq!(pulled["payload"]["data"][0]["outOrIn"], 1);
    // Trong lúc web lưu, bộ tự động và tab khác không được đẩy cùng MST.
    assert!(!s.hub.try_begin(TAX));
    assert!(!s.hub.begin_manual(999, TAX));

    s.handle("markResult", json!({ "keys": [key("a")], "success": true })).unwrap();
    assert!(s.hub.try_begin(TAX));
    s.hub.finish(TAX);
    s.handle("markResult", json!({ "keys": [key("b")], "success": false, "error": "lỗi X" }))
        .unwrap();
    let list = s.handle("listUnsynced", json!({ "page": 1, "pageSize": 50 })).unwrap();
    assert_eq!(list["total"], 1);
    assert_eq!(list["items"][0]["invoiceKey"], "b");
    assert_eq!(list["items"][0]["uploadError"], "lỗi X");
}

#[test]
fn web_reads_upload_settings_saved_in_tray() {
    let f = fixture(false);
    let mut settings = f.session.db.load_sync_settings().unwrap();
    settings.upload_batch_size = 7;
    settings.upload_delay_ms = 3_000;
    f.session.db.save_sync_settings(&settings).unwrap();
    assert_eq!(
        f.session.handle("getUploadSettings", Value::Null).unwrap(),
        json!({ "batchSize": 7, "delayMs": 3000 })
    );
}

#[test]
fn manual_sync_is_refused_while_auto_sync_is_on() {
    let f = fixture(true);
    let error = f
        .session
        .handle("pullInvoices", json!({ "keys": [key("a")] }))
        .unwrap_err();
    assert_eq!(error.code, "AUTO_SYNC_ON");
    assert!(f.session.hub.try_begin(TAX), "phải trả lại quyền khi từ chối");
}

#[tokio::test]
async fn tray_panel_syncs_through_open_web() {
    let mut f = fixture(false);
    let hub = f.session.hub.clone();
    let web = f.session.client_id;
    let tray = Session { client_id: hub.next_id(), store_code: "shop01".into(), ..f.session.clone() };
    let keys = |id: &str| vec![InvoiceKey { invoice_type: 1, invoice_key: id.into() }];

    let (result, ()) = tokio::join!(tray.sync_via_web(keys("a")), async {
        let message: Value = serde_json::from_str(&f.rx.recv().await.unwrap()).unwrap();
        assert_eq!(message["type"], "saveInvoices");
        assert!(!hub.begin_manual(web, TAX), "web không được đẩy cùng lúc");
        hub.resolve_save(web, message["id"].as_u64().unwrap(), Ok(()));
    });
    assert_eq!(result.unwrap()["saved"], 1);
    assert_eq!(tray.stats().unwrap()["unsynced"], 1);
    f.rx.recv().await.unwrap(); // statsChanged

    let (result, ()) = tokio::join!(tray.sync_via_web(keys("b")), async {
        let message: Value = serde_json::from_str(&f.rx.recv().await.unwrap()).unwrap();
        hub.resolve_save(web, message["id"].as_u64().unwrap(), Err("403".into()));
    });
    assert_eq!(result.unwrap()["failed"], 1);
    assert_eq!(tray.stats().unwrap()["failed"], 1);

    hub.disconnect(web);
    assert_eq!(tray.sync_via_web(keys("b")).await.unwrap_err().code, "OFFLINE");
    assert!(hub.try_begin(TAX), "phải trả lại quyền");
}

#[tokio::test]
async fn tray_panel_is_refused_while_auto_sync_is_on() {
    let f = fixture(true);
    let tray = Session { client_id: f.session.hub.next_id(), ..f.session.clone() };
    let keys = vec![InvoiceKey { invoice_type: 1, invoice_key: "a".into() }];
    assert_eq!(tray.sync_via_web(keys).await.unwrap_err().code, "AUTO_SYNC_ON");
    assert!(f.session.hub.try_begin(TAX));
}

#[test]
fn tabs_of_one_store_count_as_one_web_app() {
    let hub = WebSyncHub::default();
    let connect = |tax: &str, store: &str| {
        hub.connect(tax, store, "https://web.vashop.vn", mpsc::unbounded_channel().0)
    };
    connect(TAX, "shop01");
    let newest = connect(TAX, "SHOP01");
    let other = connect(TAX, "shop02");
    let tabs: Vec<usize> = hub.web_apps().iter().map(|a| a.tabs).collect();
    assert_eq!(tabs, [2, 1]);
    assert_eq!(hub.find_tab(TAX, "shop01"), Some(newest));
    hub.disconnect(other);
    assert_eq!(hub.web_apps().len(), 1);
}

#[tokio::test]
async fn auto_save_waits_for_web_answer() {
    let mut f = fixture(true);
    let hub = f.session.hub.clone();
    let id = f.session.client_id;
    let account = f.session.account().unwrap().unwrap();
    assert!(hub.is_ready(&account));
    let other_store = TaxAccount { access_code: Some("shop02".into()), ..account.clone() };
    assert!(!hub.is_ready(&other_store), "cùng MST nhưng khác cửa hàng");

    let payload = json!({ "data": [1] });
    let (saved, ()) = tokio::join!(hub.save(&account, &payload), async {
        let message: Value = serde_json::from_str(&f.rx.recv().await.unwrap()).unwrap();
        assert_eq!(message["payload"], payload);
        let request = message["id"].as_u64().unwrap();
        // Kết nối khác không được trả lời thay.
        hub.resolve_save(id + 100, request, Err("giả".into()));
        hub.resolve_save(id, request, Ok(()));
    });
    saved.unwrap();

    // Web đóng khi đang lưu: báo lỗi ngay, không chờ hết giờ.
    let (saved, ()) = tokio::join!(hub.save(&account, &payload), async {
        f.rx.recv().await.unwrap();
        hub.disconnect(id);
    });
    assert!(saved.is_err());
    assert!(!hub.is_ready(&account));
}

#[tokio::test]
async fn failed_page_is_skipped_until_reconnect() {
    let mut f = fixture(true);
    let hub = f.session.hub.clone();
    let id = f.session.client_id;
    let mut account = f.session.account().unwrap().unwrap();
    let payload = json!({ "data": [1] });
    let (saved, ()) = tokio::join!(hub.save(&account, &payload), async {
        let message: Value = serde_json::from_str(&f.rx.recv().await.unwrap()).unwrap();
        hub.resolve_save(id, message["id"].as_u64().unwrap(), Err("403".into()));
    });
    assert!(saved.unwrap_err().to_string().contains("403"));
    assert!(!hub.is_ready(&account), "chuyển sang gửi thẳng");
    account.app_auth_blocked = true;
    assert!(hub.is_ready(&account), "không gửi thẳng được thì vẫn dùng web");
}

#[tokio::test]
async fn websocket_checks_origin_and_requires_hello() {
    use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message as WsMessage};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/web-sync", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router()).await });
    let connect = |origin: Option<&'static str>| {
        let mut request = url.as_str().into_client_request().unwrap();
        if let Some(origin) = origin {
            request.headers_mut().insert("origin", origin.parse().unwrap());
        }
        tokio_tungstenite::connect_async(request)
    };

    assert!(connect(None).await.is_err());
    assert!(connect(Some("https://evil.com")).await.is_err());

    let (mut ws, _) = connect(Some("https://web.vashop.vn")).await.unwrap();
    ws.send(WsMessage::Text(json!({ "id": 5, "type": "getStats" }).to_string().into()))
        .await
        .unwrap();
    let reply = ws.next().await.unwrap().unwrap().into_text().unwrap();
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!((&reply["id"], &reply["ok"]), (&json!(5), &json!(false)));
    assert_eq!(reply["error"]["code"], "BAD_REQUEST");
    server.abort();
}
