use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageRecord {
    // Financial reconciliation is exposed only by the administrative projection.
    #[serde(skip)]
    pub settlement_status: String,
    #[serde(skip)]
    pub settlement_reason: String,
    #[serde(skip)]
    pub due_usd_microcents: i64,
    #[serde(skip)]
    pub debited_usd_microcents: i64,
    #[serde(skip)]
    pub overage_usd_microcents: i64,

    pub id: String,
    pub user_id: String,
    pub model_name: String,
    pub request_id: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub total_cost_cents: i64,
    #[serde(default)]
    pub cache_hit_tokens: i64,
    #[serde(default)]
    pub cache_creation_tokens: i64,
    #[serde(default)]
    pub cache_creation_1h_tokens: i64,
    pub request_timestamp: String,
    pub response_latency_ms: Option<i64>,
    pub status_code: Option<i32>,
    pub error_message: Option<String>,
    pub created_at: String,
    pub user_name: Option<String>,
    pub employee_id: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UsageQuery {
    pub settlement_status: Option<String>,
    pub user_id: Option<String>,
    pub search: Option<String>,
    pub model_name: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct UsageSummary {
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_cents: i64,
}
