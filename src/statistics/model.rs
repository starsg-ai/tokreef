use serde::Serialize;
// ─────────────────────────────────────────────
// Response types
// ─────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct OverviewStats {
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_cents: i64,
    pub active_users: i64,
    pub active_models: i64,
    pub avg_cost_per_request_cents: i64,
    pub avg_latency_ms: i64,
}

#[derive(Debug, Serialize)]
pub struct ModelRankingRow {
    pub model_name: String,
    pub display_name: Option<String>,
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cache_hit_tokens: i64,
    pub total_cache_creation_tokens: i64,
    pub total_cost_cents: i64,
    pub cost_percentage: f64,
    pub request_percentage: f64,
    pub avg_latency_ms: i64,
    pub currency: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ModelDetailSummary {
    pub model_name: String,
    pub display_name: Option<String>,
    pub input_price: i64,
    pub output_price: i64,
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_cents: i64,
    pub avg_latency_ms: i64,
}

#[derive(Debug, Serialize)]
pub struct ModelTopUser {
    pub user_id: String,
    pub name: String,
    pub requests: i64,
    pub cost_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct DailyTrendPoint {
    pub date: String,
    pub requests: i64,
    pub cost_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct ModelDailyTrendPoint {
    pub date: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct UserRankingRow {
    pub user_id: String,
    pub employee_id: String,
    pub name: String,
    pub email: String,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
    /// Organization memberships supersede the three flat fields above.
    pub org_nodes: Vec<crate::org::model::OrgNodeBrief>,
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_tokens: i64,
    pub total_cache_hit_tokens: i64,
    pub total_cache_creation_tokens: i64,
    pub total_cost_cents: i64,
    pub quota_amount_microcents: Option<i64>,
    pub quota_used_microcents: Option<i64>,
    pub quota_usage_percentage: Option<f64>,
    pub top_model: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UserDetailSummary {
    pub total_requests: i64,
    pub total_cost_cents: i64,
    pub avg_latency_ms: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_tokens: i64,
}

#[derive(Debug, Serialize)]
pub struct UserModelBreakdown {
    pub model_name: String,
    pub requests: i64,
    pub cost_cents: i64,
    pub percentage: f64,
}

#[derive(Debug, Serialize)]
pub struct TrendDataPoint {
    pub timestamp: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct DepartmentGroupRow {
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
    /// Populate these fields for org_node and leave the old grouping fields unset, or vice versa.
    pub org_node_id: Option<String>,
    pub org_node_code: Option<String>,
    pub org_node_name: Option<String>,
    pub user_count: i64,
    pub active_users: i64,
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_tokens: i64,
    pub total_cache_hit_tokens: i64,
    pub total_cache_creation_tokens: i64,
    pub total_cost_cents: i64,
    pub cost_percentage: f64,
    pub top_model: Option<String>,
    pub avg_cost_per_user_cents: i64,
}

#[derive(Debug, Serialize)]
pub struct QuotaAlertRow {
    pub user_id: String,
    pub name: String,
    pub employee_id: String,
    pub department: Option<String>,
    pub used_microcents: i64,
    pub amount_microcents: i64,
    pub usage_pct: f64,
}

// ─────────────────────────────────────────────
#[derive(Debug, Serialize)]
pub struct AgentUsageSummary {
    pub total_requests: i64,
    pub total_cost_cents_usd: i64,
    pub total_cost_cents_cny: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cache_read_tokens: i64,
    pub total_cache_creation_tokens: i64,
}
