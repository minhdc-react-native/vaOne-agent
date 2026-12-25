use crate::models::system::{AppState, AuthConfig, TenantState, TokenState};
use crate::state::APP_STATE;

impl TenantState {
    /// Nhận token do trang web `origin` nộp.
    ///
    /// Trang khác với trang đang giữ tenant chỉ được thay trọn bộ token và địa
    /// chỉ. Nếu cho thay riêng địa chỉ, trang lạ sẽ khiến tray gửi token đang
    /// có tới máy chủ của họ.
    fn accept_token(
        &mut self,
        origin: Option<String>,
        token: Option<TokenState>,
        auth: AuthConfig,
    ) {
        if self.origin != origin {
            if let Some(token) = token {
                self.origin = origin;
                self.token = Some(token);
                self.auth = Some(auth);
            }
            return;
        }

        self.auth = Some(auth);

        match token {
            Some(token) => {
                let should_update = match &self.token {
                    Some(current) => token.version > current.version,
                    None => true,
                };

                if should_update {
                    self.token = Some(token);
                }
            }
            // logout
            None => self.token = None,
        }
    }
}

pub struct TokenManager;

impl TokenManager {
    /// Tạo tenant nếu chưa có
    fn tenant_mut<'a>(state: &'a mut AppState, tenant_id: &str) -> &'a mut TenantState {
        state.tenants.entry(tenant_id.to_string()).or_default()
    }

    /// Web sync token sang tray
    pub fn sync(
        tenant_id: &str,
        origin: Option<String>,
        token: Option<TokenState>,
        auth: AuthConfig,
    ) {
        let mut state = APP_STATE
            .get()
            .expect("APP_STATE not initialized")
            .lock()
            .unwrap();

        Self::tenant_mut(&mut state, tenant_id).accept_token(origin, token, auth);
    }

    /// Token cùng địa chỉ dùng token đó, lấy trong một lần khóa để token của
    /// trang này không bao giờ đi với địa chỉ của trang khác.
    pub fn credentials(tenant_id: &str) -> Option<(TokenState, AuthConfig)> {
        let state = APP_STATE
            .get()
            .expect("APP_STATE not initialized")
            .lock()
            .unwrap();
        let tenant = state.tenants.get(tenant_id)?;

        Some((tenant.token.clone()?, tenant.auth.clone()?))
    }

    /// Đánh dấu web online
    pub fn set_web_online(tenant_id: &str, online: bool) {
        let mut state = APP_STATE
            .get()
            .expect("APP_STATE not initialized")
            .lock()
            .unwrap();

        let tenant = Self::tenant_mut(&mut state, tenant_id);

        tenant.web_online = online;
    }

    /// heartbeat
    pub fn heartbeat(tenant_id: &str, timestamp: i64) {
        let mut state = APP_STATE
            .get()
            .expect("APP_STATE not initialized")
            .lock()
            .unwrap();

        let tenant = Self::tenant_mut(&mut state, tenant_id);

        tenant.last_heartbeat = timestamp;
        tenant.web_online = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(access: &str, version: i64) -> Option<TokenState> {
        Some(TokenState {
            access_token: access.into(),
            version,
            ..Default::default()
        })
    }

    fn auth(host: &str) -> AuthConfig {
        AuthConfig {
            post_data_url: format!("{host}/data"),
            refresh_url: format!("{host}/token"),
            client_id: String::new(),
            client_secret: String::new(),
            scope: None,
        }
    }

    fn current(tenant: &TenantState) -> (Option<&str>, &str) {
        (
            tenant.token.as_ref().map(|t| t.access_token.as_str()),
            tenant.auth.as_ref().unwrap().refresh_url.as_str(),
        )
    }

    #[test]
    fn another_page_cannot_redirect_or_clear_the_stored_token() {
        let app = || Some("https://app.example".to_string());
        let evil = || Some("https://evil.example".to_string());
        let mut tenant = TenantState::default();
        tenant.accept_token(app(), token("real", 5), auth("app"));

        // Không token: không đổi được địa chỉ, không đăng xuất hộ.
        tenant.accept_token(evil(), None, auth("evil"));
        assert_eq!(current(&tenant), (Some("real"), "app/token"));
        assert_eq!(tenant.origin, app());

        // Có token, kể cả phiên bản cũ: thay trọn bộ, không trộn với token cũ.
        tenant.accept_token(evil(), token("fake", 0), auth("evil"));
        assert_eq!(current(&tenant), (Some("fake"), "evil/token"));
        assert_eq!(tenant.origin, evil());
    }

    #[test]
    fn owner_page_keeps_newest_token_and_can_log_out() {
        let app = || Some("https://app.example".to_string());
        let mut tenant = TenantState::default();
        tenant.accept_token(app(), token("new", 5), auth("a"));
        tenant.accept_token(app(), token("old", 4), auth("b"));
        assert_eq!(current(&tenant), (Some("new"), "b/token"));
        tenant.accept_token(app(), None, auth("b"));
        assert_eq!(current(&tenant).0, None);
    }
}
