use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde::{Deserialize, Serialize};

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;
use crate::statistics::repository;

// ─────────────────────────────────────────────
// Query parameter types
// ─────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct DateRangeQuery {
    #[serde(default = "default_start")]
    pub start: String,
    #[serde(default = "default_end")]
    pub end: String,
}

fn default_start() -> String {
    crate::tz::now_month_start()
}

fn default_end() -> String {
    crate::tz::now_date()
}

/// Ensure end date includes the full day (append 23:59:59 if date-only).
fn normalize_end(end: &str) -> String {
    if end.len() == 10 {
        format!("{}T23:59:59", end)
    } else {
        end.to_string()
    }
}

#[derive(Debug, Deserialize)]
pub struct ModelRankingQuery {
    #[serde(default = "default_start")]
    pub start: String,
    #[serde(default = "default_end")]
    pub end: String,
    #[serde(default = "default_sort_cost")]
    pub sort_by: String,
}

fn default_sort_cost() -> String {
    "cost".to_string()
}

#[derive(Debug, Deserialize)]
pub struct UserRankingQuery {
    #[serde(default = "default_start")]
    pub start: String,
    #[serde(default = "default_end")]
    pub end: String,
    #[serde(default = "default_sort_cost")]
    pub sort_by: String,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    /// Filter by subtree for current records. The two fields above use older columns.
    pub org_node_id: Option<String>,
    #[serde(default = "default_page")]
    pub page: i64,
    #[serde(default = "default_page_size")]
    pub page_size: i64,
}

fn default_page() -> i64 {
    1
}
fn default_page_size() -> i64 {
    20
}

#[derive(Debug, Deserialize)]
pub struct TrendsQuery {
    #[serde(default = "default_start")]
    pub start: String,
    #[serde(default = "default_end")]
    pub end: String,
    #[serde(default = "default_granularity")]
    pub granularity: String,
    pub model: Option<String>,
    pub user_id: Option<String>,
}

fn default_granularity() -> String {
    "day".to_string()
}

#[derive(Debug, Deserialize)]
pub struct DepartmentQuery {
    #[serde(default = "default_start")]
    pub start: String,
    #[serde(default = "default_end")]
    pub end: String,
    #[serde(default = "default_group_by")]
    pub group_by: String,
}

fn default_group_by() -> String {
    "department".to_string()
}

#[derive(Debug, Deserialize)]
pub struct QuotaAlertQuery {
    #[serde(default = "default_threshold")]
    pub threshold: f64,
}

fn default_threshold() -> f64 {
    80.0
}

// ─────────────────────────────────────────────
// Response wrappers
// ─────────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct OverviewResponse {
    pub period: Period,
    #[serde(flatten)]
    pub stats: repository::OverviewStats,
    pub display_currency: String,
}

#[derive(Debug, Serialize)]
pub struct Period {
    pub start: String,
    pub end: String,
}

#[derive(Debug, Serialize)]
pub struct ModelRankingResponse {
    pub models: Vec<repository::ModelRankingRow>,
}

#[derive(Debug, Serialize)]
pub struct ModelDetailResponse {
    pub model: repository::ModelDetailSummary,
    pub top_users: Vec<repository::ModelTopUser>,
    pub daily_trend: Vec<repository::ModelDailyTrendPoint>,
}

#[derive(Debug, Serialize)]
pub struct UserRankingResponse {
    pub users: Vec<repository::UserRankingRow>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
    pub display_currency: String,
}

#[derive(Debug, Serialize)]
pub struct UserDetailResponse {
    pub user: UserInfo,
    pub period: Period,
    pub quota: Option<QuotaInfo>,
    pub summary: repository::UserDetailSummary,
    pub by_model: Vec<repository::UserModelBreakdown>,
    pub daily_trend: Vec<repository::DailyTrendPoint>,
    pub display_currency: String,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id: String,
    pub employee_id: String,
    pub name: String,
    pub business_unit: Option<String>,
    pub department: Option<String>,
    pub team: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct QuotaInfo {
    pub amount_microcents: i64,
    pub used_microcents: i64,
    pub remaining_microcents: i64,
    pub usage_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct TrendsResponse {
    pub granularity: String,
    pub data_points: Vec<repository::TrendDataPoint>,
    pub display_currency: String,
}

#[derive(Debug, Serialize)]
pub struct DepartmentResponse {
    pub group_by: String,
    pub groups: Vec<repository::DepartmentGroupRow>,
    pub display_currency: String,
}

#[derive(Debug, Serialize)]
pub struct QuotaAlertResponse {
    pub threshold_pct: f64,
    pub alerts: Vec<repository::QuotaAlertRow>,
}

// ─────────────────────────────────────────────
// Handlers
// ─────────────────────────────────────────────

/// GET /admin/v1/stats/overview
pub async fn overview(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(q): Query<DateRangeQuery>,
) -> Result<Json<OverviewResponse>, AppError> {
    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let display = state.runtime.display_currency.read().unwrap().clone();
    let stats = state
        .stores
        .reports
        .query_overview(&q.start, &normalize_end(&q.end), &display, rate)
        .await?;
    Ok(Json(OverviewResponse {
        period: Period {
            start: q.start,
            end: q.end,
        },
        stats,
        display_currency: display,
    }))
}

/// GET /admin/v1/stats/models
pub async fn model_ranking(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(q): Query<ModelRankingQuery>,
) -> Result<Json<ModelRankingResponse>, AppError> {
    let models = state
        .stores
        .reports
        .query_model_ranking(&q.start, &normalize_end(&q.end), &q.sort_by)
        .await?;
    Ok(Json(ModelRankingResponse { models }))
}

/// GET /admin/v1/stats/models/:id
pub async fn model_detail(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(model_name): Path<String>,
    Query(q): Query<DateRangeQuery>,
) -> Result<Json<ModelDetailResponse>, AppError> {
    let end = normalize_end(&q.end);
    let model = state
        .stores
        .reports
        .query_model_detail(&model_name, &q.start, &end)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Model '{}' not found", model_name)))?;

    let top_users = state
        .stores
        .reports
        .query_model_top_users(&model_name, &q.start, &end, 10)
        .await?;
    let daily_trend = state
        .stores
        .reports
        .query_model_daily_trend(&model_name, &q.start, &end)
        .await?;

    Ok(Json(ModelDetailResponse {
        model,
        top_users,
        daily_trend,
    }))
}

/// GET /admin/v1/stats/users
pub async fn user_ranking(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(q): Query<UserRankingQuery>,
) -> Result<Json<UserRankingResponse>, AppError> {
    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let display = state.runtime.display_currency.read().unwrap().clone();
    let (users, total) = state
        .stores
        .reports
        .query_user_ranking(
            &q.start,
            &normalize_end(&q.end),
            &q.sort_by,
            q.business_unit.as_deref(),
            q.department.as_deref(),
            q.org_node_id.as_deref(),
            q.page,
            q.page_size,
            &display,
            rate,
        )
        .await?;
    Ok(Json(UserRankingResponse {
        users,
        total,
        page: q.page,
        page_size: q.page_size,
        display_currency: display,
    }))
}

/// GET /admin/v1/stats/users/:id
pub async fn user_detail(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(user_id): Path<String>,
    Query(q): Query<DateRangeQuery>,
) -> Result<Json<UserDetailResponse>, AppError> {
    // Fetch user info
    let user_row = state.stores.reports.profile(&user_id).await?;
    let user = UserInfo {
        id: user_row.0,
        employee_id: user_row.1,
        name: user_row.2,
        business_unit: user_row.3,
        department: user_row.4,
        team: user_row.5,
    };

    // Fetch quota
    let balance = state.stores.budget.summary(&user_id).await?;
    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let display = state.runtime.display_currency.read().unwrap().clone();
    let conv = |v: i64| crate::billing::service::convert_currency(v, "USD", &display, rate);

    let quota = Some({
        let limit = balance.amount_microcents;
        let used = balance.used_microcents;
        let remaining = balance.remaining_microcents;
        // pct from USD values (ratio, currency-independent); amounts shown in display currency.
        let pct = if limit > 0 {
            (used as f64 / limit as f64) * 100.0
        } else {
            0.0
        };
        QuotaInfo {
            amount_microcents: conv(limit),
            used_microcents: conv(used),
            remaining_microcents: conv(remaining),
            usage_pct: pct,
        }
    });

    let end = normalize_end(&q.end);
    let summary = state
        .stores
        .reports
        .query_user_detail_summary(&user_id, &q.start, &end, &display, rate)
        .await?;
    let by_model = state
        .stores
        .reports
        .query_user_model_breakdown(&user_id, &q.start, &end, &display, rate)
        .await?;
    let daily_trend = state
        .stores
        .reports
        .query_user_daily_trend(&user_id, &q.start, &end, &display, rate)
        .await?;

    Ok(Json(UserDetailResponse {
        user,
        period: Period {
            start: q.start,
            end: q.end,
        },
        quota,
        summary,
        by_model,
        daily_trend,
        display_currency: display,
    }))
}

/// GET /admin/v1/stats/trends
pub async fn trends(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(q): Query<TrendsQuery>,
) -> Result<Json<TrendsResponse>, AppError> {
    // Validate granularity
    if !["hour", "day", "week", "month"].contains(&q.granularity.as_str()) {
        return Err(AppError::BadRequest(
            "granularity must be one of: hour, day, week, month".to_string(),
        ));
    }

    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let display = state.runtime.display_currency.read().unwrap().clone();
    let data_points = state
        .stores
        .reports
        .query_trends(
            &q.start,
            &normalize_end(&q.end),
            &q.granularity,
            q.model.as_deref(),
            q.user_id.as_deref(),
            &display,
            rate,
        )
        .await?;

    Ok(Json(TrendsResponse {
        granularity: q.granularity,
        data_points,
        display_currency: display,
    }))
}

/// GET /admin/v1/stats/departments
pub async fn department_stats(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(q): Query<DepartmentQuery>,
) -> Result<Json<DepartmentResponse>, AppError> {
    if !["org_node", "business_unit", "department", "team"].contains(&q.group_by.as_str()) {
        return Err(AppError::BadRequest(
            "group_by must be one of: org_node, business_unit, department, team".to_string(),
        ));
    }

    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let display = state.runtime.display_currency.read().unwrap().clone();
    let end = normalize_end(&q.end);
    // org_node uses actual memberships. The other groups use older columns.
    let groups = if q.group_by == "org_node" {
        state
            .stores
            .reports
            .query_org_node_stats(&q.start, &end, &display, rate)
            .await?
    } else {
        state
            .stores
            .reports
            .query_department_stats(&q.start, &end, &q.group_by, &display, rate)
            .await?
    };

    Ok(Json(DepartmentResponse {
        group_by: q.group_by,
        groups,
        display_currency: display,
    }))
}

/// GET /admin/v1/stats/quota-alerts
pub async fn quota_alerts(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(q): Query<QuotaAlertQuery>,
) -> Result<Json<QuotaAlertResponse>, AppError> {
    let alerts = state.stores.reports.query_quota_alerts(q.threshold).await?;
    Ok(Json(QuotaAlertResponse {
        threshold_pct: q.threshold,
        alerts,
    }))
}
