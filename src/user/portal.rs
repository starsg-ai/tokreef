use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::middleware::{ProxyAuth, UserAuth};
use crate::billing::model::UsageQuery;
use crate::error::AppError;
use crate::state::PortalState;
use crate::statistics::repository::AgentUsageSummary;

#[derive(Debug, Deserialize)]
pub struct DateRangeQuery {
    pub start: Option<String>,
    pub end: Option<String>,
}

/// If end date is date-only (e.g. "2026-04-15"), append T23:59:59 to include the full day.
fn normalize_end(end: &str) -> String {
    if end.len() == 10 {
        format!("{}T23:59:59", end)
    } else {
        end.to_string()
    }
}

/// GET /user/v1/me — own profile + quota info.
pub async fn get_me(
    State(state): State<PortalState>,
    user: UserAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    let u = state
        .stores
        .employees
        .find_user_by_id(&user.user_id)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    let quota = state.stores.budget.summary(&user.user_id).await?;
    let active_key = state.stores.credentials.has_key(&user.user_id).await?;
    // members.csv writes org_membership without populating users.department.
    let org_nodes: Vec<_> = state
        .stores
        .organization
        .list_user_nodes(&user.user_id)
        .await?
        .into_iter()
        .map(|n| serde_json::json!({ "id": n.id, "code": n.code, "name": n.name }))
        .collect();

    Ok(Json(serde_json::json!({
        "user": {
            "id": u.id,
            "name": u.name,
            "email": u.email,
            "employee_id": u.employee_id,
            "department": u.department,
            "org_nodes": org_nodes,
            "business_unit": u.business_unit,
            "team": u.team,
            "has_api_key":active_key,"auth_version":user.version,
        },
        "quota": quota,
    })))
}

/// GET /user/v1/usage/summary — own usage summary: KPIs, model breakdown, daily trend.
pub async fn get_my_usage_summary(
    State(state): State<PortalState>,
    user: UserAuth,
    Query(query): Query<DateRangeQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let start = query.start.unwrap_or_else(|| crate::tz::now_month_start());
    let end = query
        .end
        .map(|e| normalize_end(&e))
        .unwrap_or_else(|| crate::tz::now_end_of_day());

    // Portal (end-user) stays in USD end-to-end for self-consistency with the USD quota
    // shown here; the admin-facing stats pages honor the configured display currency.
    let summary = state
        .stores
        .reports
        .query_user_detail_summary(&user.user_id, &start, &end, "USD", 7.0)
        .await?;
    let model_breakdown = state
        .stores
        .reports
        .query_user_model_breakdown(&user.user_id, &start, &end, "USD", 7.0)
        .await?;
    let daily_trend = state
        .stores
        .reports
        .query_user_daily_trend(&user.user_id, &start, &end, "USD", 7.0)
        .await?;

    Ok(Json(serde_json::json!({
        "summary": summary,
        "model_breakdown": model_breakdown,
        "daily_trend": daily_trend,
    })))
}

/// Convert a micro-cent amount to a currency amount (e.g. 12_345_000_000 → 123.45).
fn micro_cents_to_amount(v: i64) -> f64 {
    let amount = v as f64 / 100.0 / 1_000_000.0;
    (amount * 1_000_000.0).round() / 1_000_000.0
}

/// End of the current quota period = period start + 1 month (reset day is
/// clamped to 1..=28 by quota::service, so the same day always exists).
fn compute_period_end(period_start: &str) -> Option<String> {
    let d = period_start
        .get(..10)
        .and_then(|s| jiff::civil::Date::strptime("%Y-%m-%d", s).ok())?;
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    jiff::civil::Date::new(y, m, d.day())
        .ok()
        .map(|e| e.strftime("%Y-%m-%dT00:00:00").to_string())
}

fn usage_json(s: &AgentUsageSummary) -> serde_json::Value {
    serde_json::json!({
        "request_count": s.total_requests,
        "input_tokens": s.total_input_tokens,
        "output_tokens": s.total_output_tokens,
        "cache_read_tokens": s.total_cache_read_tokens,
        "cache_creation_tokens": s.total_cache_creation_tokens,
        "total_tokens": s.total_input_tokens + s.total_output_tokens,
        "cost": micro_cents_to_amount(s.total_cost_cents_usd),
        "cost_cny": micro_cents_to_amount(s.total_cost_cents_cny),
        "currency": "USD",
    })
}

/// GET /v1/me/usage (proxy port, API-key auth) — agent self-service:
/// quota balance, current period, token usage for the period and today.
pub async fn get_agent_usage(
    State(state): State<PortalState>,
    auth: ProxyAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    let user_id = auth.user_id;

    let u = state
        .stores
        .employees
        .find_user_by_id(&user_id)
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let now = crate::tz::now();

    let summary = state.stores.budget.summary(&user_id).await?;
    let (limit_usd, used_usd, remaining_usd) = (
        summary.amount_microcents,
        summary.used_microcents,
        summary.remaining_microcents,
    );
    let period_start = Some(summary.period_start);
    let to_cny = |v: i64| crate::billing::service::convert_currency(v, "USD", "CNY", rate);
    let percentage = if limit_usd > 0 {
        (used_usd as f64 / limit_usd as f64) * 100.0
    } else {
        0.0
    };

    let usage_start = period_start
        .clone()
        .unwrap_or_else(|| format!("{}-01T00:00:00", &crate::tz::now_date()[..7]));
    let period_summary = state
        .stores
        .reports
        .query_agent_usage_summary(&user_id, &usage_start, &now, rate)
        .await?;
    let today_start = format!("{}T00:00:00", crate::tz::now_date());
    let today_summary = state
        .stores
        .reports
        .query_agent_usage_summary(&user_id, &today_start, &now, rate)
        .await?;

    Ok(Json(serde_json::json!({
        "user": {
            "id": u.id,
            "name": u.name,
            "email": u.email,
        },
        "usd_to_cny_rate": rate,
        "quota": {
            "limit": micro_cents_to_amount(limit_usd),
            "used": micro_cents_to_amount(used_usd),
            "remaining": micro_cents_to_amount(remaining_usd),
            "limit_cny": micro_cents_to_amount(to_cny(limit_usd)),
            "used_cny": micro_cents_to_amount(to_cny(used_usd)),
            "remaining_cny": micro_cents_to_amount(to_cny(remaining_usd)),
            "currency": "USD",
            "percentage": (percentage * 100.0).round() / 100.0,
            "quota_exceeded": remaining_usd <= 0,
            "period_start": period_start,
            "period_end": period_start.as_deref().and_then(compute_period_end),
        },
        "usage": usage_json(&period_summary),
        "today": usage_json(&today_summary),
    })))
}

/// GET /user/v1/usage — own usage records (paginated).
pub async fn get_my_usage(
    State(state): State<PortalState>,
    user: UserAuth,
    Query(query): Query<UsageQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Force user_id to own user — ignore any user_id in query params
    let forced_query = UsageQuery {
        settlement_status: None,
        user_id: Some(user.user_id.clone()),
        search: None,
        model_name: query.model_name,
        start: query.start,
        end: query.end,
        page: query.page,
        page_size: query.page_size,
    };

    let (records, total) = state.stores.usage.list_usage_records(&forced_query).await?;

    Ok(Json(serde_json::json!({
        "records": records,
        "total": total,
        "page": forced_query.page.unwrap_or(1),
        "page_size": forced_query.page_size.unwrap_or(20),
    })))
}

#[derive(Deserialize)]
pub struct RevealRequest {
    #[serde(default)]
    pub api_key: String,
}

pub async fn reveal(
    State(state): State<Arc<crate::state::AppState>>,
    user: UserAuth,
    Json(proof): Json<RevealRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    let now = crate::tz::unix_seconds();
    let recent = user.recent_auth.is_some_and(|t| t <= now && t >= now - 300);
    if !recent {
        let identity = state
            .stores
            .credentials
            .authenticate(&crate::auth::service::hash_sk(&proof.api_key))
            .await?;
        if proof.api_key.is_empty() || identity != Some((user.user_id.clone(), user.version)) {
            state.stores.credentials.denied(&user.user_id).await?;
            return Err(AppError::Forbidden(
                "Reauthenticate with your active key or a recent verified SSO login".into(),
            ));
        }
    }
    let value = state
        .stores
        .credentials
        .reveal(&user.user_id, user.version, "self")
        .await?;
    Ok(Json(serde_json::json!({"secret_key":value})))
}
