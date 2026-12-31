use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Domain model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub employee_id: String,
    pub email: String,
    pub name: String,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
    pub is_active: bool,
    pub auth_version: i64,
    pub created_at: String,
    pub updated_at: String,
}

// ---------------------------------------------------------------------------
// Request / Response DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub employee_id: String,
    pub email: String,
    pub name: String,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserRequest {
    pub name: Option<String>,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UserResponse {
    pub id: String,
    pub employee_id: String,
    pub email: String,
    pub name: String,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
    /// Use memberships for new imports. The three fields above are historical.
    pub org_nodes: Vec<crate::org::model::OrgNodeBrief>,
    pub is_active: bool,
    pub auth_version: i64,
    pub created_at: String,
    pub updated_at: String,
    /// SK prefix like "sk-tr-ab12cd..."  (always present for active users)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sk_prefix: Option<String>,
    /// Plaintext SK, only returned on create / rotate (one-time)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
    /// Quota info (optional, included in detail endpoint)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota: Option<UserQuotaInfo>,
}

#[derive(Debug, Serialize)]
pub struct UserQuotaInfo {
    pub amount_microcents: i64,
    pub used_microcents: i64,
    pub remaining_microcents: i64,
    pub direct_microcents: Option<i64>,
    pub period_start: String,
    pub sources: i64,
}

impl UserResponse {
    /// Build a response from a `User` without secret key or quota.
    pub fn from_user(user: User, sk_prefix: Option<String>) -> Self {
        Self {
            id: user.id,
            employee_id: user.employee_id,
            email: user.email,
            name: user.name,
            business_unit: user.business_unit,
            department: user.department,
            team: user.team,
            org_nodes: Vec::new(),
            is_active: user.is_active,
            auth_version: user.auth_version,
            created_at: user.created_at,
            updated_at: user.updated_at,
            sk_prefix,
            secret_key: None,
            quota: None,
        }
    }
}

// ---------------------------------------------------------------------------
// List query
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct UserListQuery {
    pub search: Option<String>,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
    /// Filter current records by subtree instead of the old fields above.
    pub org_node_id: Option<String>,
    pub is_active: Option<bool>,
    #[serde(default = "default_page")]
    pub page: u32,
    #[serde(default = "default_page_size")]
    pub page_size: u32,
}

fn default_page() -> u32 {
    1
}
fn default_page_size() -> u32 {
    20
}

#[derive(Debug, Serialize)]
pub struct UserListResponse {
    pub users: Vec<UserResponse>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

// ---------------------------------------------------------------------------
// Batch import
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
pub struct BatchImportResult {
    pub batch_id: String,
    pub total: i64,
    pub success: i64,
    pub skipped: i64,
    pub failed: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchImport {
    pub id: String,
    pub admin_user_id: String,
    pub file_name: String,
    pub total_rows: i64,
    pub success_count: i64,
    pub skipped_count: i64,
    pub failed_count: i64,
    pub result_csv: Option<String>,
    pub result_expires_at: Option<String>,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
pub struct BatchImportListResponse {
    pub imports: Vec<BatchImportSummary>,
    pub total: i64,
}

#[derive(Debug, Serialize)]
pub struct BatchImportSummary {
    pub id: String,
    pub file_name: String,
    pub total_rows: i64,
    pub success_count: i64,
    pub skipped_count: i64,
    pub failed_count: i64,
    pub status: String,
    pub result_expired: bool,
    pub can_download_keys: bool,
    pub created_at: String,
}
