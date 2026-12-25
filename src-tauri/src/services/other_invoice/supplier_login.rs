//! Tài khoản M-SMI hoặc SaveInvoice của một lượt đồng bộ. Hai nhà cung cấp không
//! có refresh token, nên khi token bị từ chối (HTTP 401) thì đăng nhập lại bằng
//! mật khẩu người dùng đã chọn lưu.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};

use super::web_receive::{lock, Supplier, REQUEST_DELAY_MS};
use crate::api::http;

pub(super) const M_SMI_HOST: &str = "https://qlhd.minvoice.com.vn";
pub(super) const SAVE_INVOICE_HOST: &str = "https://login.saveinvoice.vn";

/// Token xin lại gần nhất. Trang đăng nhập vẫn giữ token cũ (`origin`) nên lượt
/// sau gửi token đó thì đổi sang token này.
struct Renewed {
    origin: String,
    token: String,
    id: String,
}

static RENEWED: Mutex<Option<Renewed>> = Mutex::new(None);

/// Không derive Debug để mật khẩu không lọt vào log.
pub(super) struct SupplierLogin {
    pub supplier: Supplier,
    pub host: String,
    pub token: String,
    /// Mã tài khoản, chỉ SaveInvoice cần.
    pub id: String,
    tax_code: String,
    username: String,
    /// Trống: người dùng không lưu mật khẩu, không tự đăng nhập lại.
    password: String,
    origin: String,
    /// Vừa đăng nhập lại mà vẫn bị từ chối thì không thử nữa, tránh bị khóa tài khoản.
    just_renewed: bool,
}

impl SupplierLogin {
    pub fn new(supplier: Supplier, tax_code: &str, username: &str, password: String, token: String, id: String) -> Self {
        let host = if supplier == Supplier::SaveInvoice { SAVE_INVOICE_HOST } else { M_SMI_HOST };
        let mut login = Self {
            supplier,
            host: host.into(),
            origin: token.clone(),
            token,
            id,
            tax_code: tax_code.into(),
            username: username.into(),
            password,
            just_renewed: false,
        };
        if let Some(renewed) = lock(&RENEWED).as_ref().filter(|r| r.origin == login.origin) {
            login.token = renewed.token.clone();
            login.id = renewed.id.clone();
        }
        login
    }

    /// Token vừa dùng được.
    pub fn accepted(&mut self) {
        self.just_renewed = false;
    }

    /// Xin token mới. False: không xin được nữa, người dùng phải tự đăng nhập.
    /// Err: lỗi mạng hoặc máy chủ, chưa biết tài khoản còn đúng hay không.
    pub async fn renew(&mut self) -> Result<bool, String> {
        if self.password.is_empty() || self.just_renewed {
            return Ok(false);
        }
        let result = match self.supplier {
            Supplier::SaveInvoice => self.save_invoice_token().await,
            _ => self.m_smi_token().await,
        };
        let (token, id) = match result {
            Ok(Some(login)) => login,
            Ok(None) => return Ok(false),
            Err(e) if e.starts_with("HTTP 4") && !e.starts_with("HTTP 408") && !e.starts_with("HTTP 429") => {
                return Ok(false)
            }
            Err(e) => return Err(e),
        };
        self.just_renewed = true;
        *lock(&RENEWED) = Some(Renewed { origin: self.origin.clone(), token: token.clone(), id: id.clone() });
        self.token = token;
        self.id = id;
        Ok(true)
    }

    fn body(&self) -> Value {
        json!({ "taxCode": self.tax_code, "username": self.username, "password": self.password })
    }

    async fn list(&self, path: &str, token: Option<&str>) -> Result<Vec<Value>, String> {
        let event = json!({
            "first": 0, "rows": 20, "page": 0, "sortField": null, "sortOrder": null,
            "filters": { "tags": { "value": null, "matchMode": "in" } },
        });
        let headers = token.map(|t| HashMap::from([("apiToken".to_string(), t.to_string())]));
        let params = HashMap::from([("lazyLoadEvent".to_string(), event)]);
        let url = format!("{}{path}", self.host);
        let res = http::get(&url, None, Some(REQUEST_DELAY_MS), headers, Some(params)).await?;
        Ok(res["items"].as_array().cloned().unwrap_or_default())
    }

    /// Như `mInvoiceService.requestToken` của trang đăng nhập.
    async fn m_smi_token(&self) -> Result<Option<(String, String)>, String> {
        let url = format!("{}/api/users/login", self.host);
        let user = http::post(&url, &self.body(), None, Some(REQUEST_DELAY_MS), None).await?;
        let Some(id) = filled(&user["_id"]) else { return Ok(None) };
        let tokens = self.list("/api/users/api_tokens", None).await?;
        let token = tokens.iter().find(|t| t["user"] == id.as_str()).and_then(|t| filled(&t["token"]));
        Ok(token.map(|token| (token, id)))
    }

    /// Như `saveInvoiceService.requestToken` của trang đăng nhập.
    async fn save_invoice_token(&self) -> Result<Option<(String, String)>, String> {
        let url = format!("{}/api/users/api-token", self.host);
        let res = http::post(&url, &self.body(), None, Some(REQUEST_DELAY_MS), None).await?;
        let Some(token) = filled(&res["token"]) else { return Ok(None) };
        let accounts = self.list("/api/external_accounts", Some(&token)).await?;
        let id = accounts
            .iter()
            .find(|a| a["username"] == self.tax_code.as_str())
            .and_then(|a| filled(&a["_id"]));
        Ok(id.map(|id| (token, id)))
    }
}

/// Người dùng vừa đăng nhập: token của trang đăng nhập là mới nhất.
pub(super) fn forget_renewed() {
    *lock(&RENEWED) = None;
}

fn filled(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}
