use serde::Deserialize;
#[derive(Debug, Deserialize)]
pub struct RequestLogQuery {
    #[serde(default = "default_rl_page")]
    pub page: i64,
    #[serde(default = "default_rl_page_size")]
    pub page_size: i64,
    pub user_id: Option<String>,
    pub search: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
}
fn default_rl_page() -> i64 {
    1
}
fn default_rl_page_size() -> i64 {
    20
}

#[derive(Debug, Deserialize)]
pub struct AuditLogQuery {
    #[serde(default = "default_page")]
    pub page: i64,
    #[serde(default = "default_page_size")]
    pub page_size: i64,
    pub action: Option<String>,
    pub admin_user_id: Option<String>,
}

fn default_page() -> i64 {
    1
}
fn default_page_size() -> i64 {
    20
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AdminUser {
    pub auth_version: i64,
    pub id: String,
    pub username: String,
    pub password_hash: String,
    pub display_name: String,
    pub role: String,
    pub is_active: i32,
    pub last_login_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Count successful imports and report failed rows starting at 2 after the header.
#[derive(Debug, Default, serde::Serialize)]
pub struct ImportResult {
    pub ok: usize,
    pub failed: usize,
    pub errors: Vec<RowError>,
}

#[derive(Debug, serde::Serialize)]
pub struct RowError {
    pub row: usize,
    pub message: String,
}
