use crate::{
    application::review::{config, preview_sample, probe},
    domains::review::{Mode, Profile, ReviewConfig},
    error::AppError,
};
use crate::{auth::middleware::AdminAuth, state::AppState};
use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;
use serde_json::json;
use serde_json::Value;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct Preview {
    review: ReviewConfig,
    #[serde(default)]
    profile: Profile,
    #[serde(default)]
    sample: String,
}

pub async fn preview(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(mut req): Json<Preview>,
) -> Result<Json<Value>, AppError> {
    if req.sample.len() > 32768 {
        return Err(AppError::ReviewLimit);
    }
    let old = state.runtime.review.config.read().unwrap().clone();
    if req.review.mode == Mode::Rules {
        req.review.mode = Mode::Full
    }
    config::prepare(state.runtime.review.client.as_ref(), &mut req.review, &old)?;
    let cfg = config::resolved(&req.review, &state.runtime.upstream_live.read().unwrap())?;
    state
        .stores
        .audit
        .control_event(&admin.admin_id, "review_test", "review", "requested")
        .await?;
    if req.sample.trim().is_empty() {
        probe(&state, &cfg).await?;
        return Ok(Json(json!({"ok":true})));
    }
    Ok(Json(preview_sample(&state, &cfg, req.profile, req.sample).await?))
}

#[derive(Deserialize)]
pub struct Range {
    start: Option<String>,
    end: Option<String>,
}
pub async fn daily(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Query(range): Query<Range>,
) -> Result<Json<Value>, AppError> {
    let start = range.start.unwrap_or_else(crate::tz::now_date);
    let end = range.end.unwrap_or_else(crate::tz::now_date);
    if start > end
        || [&start, &end]
            .iter()
            .any(|d| d.len() != 10 || d.parse::<jiff::civil::Date>().is_err())
    {
        return Err(AppError::BadRequest("Invalid date range".into()));
    }
    let rows = state
        .runtime
        .review
        .stats
        .list(state.stores.review.as_ref(), &start, &end)
        .await?;
    let records:Vec<_>=rows.into_iter().rev().map(|((day,model,reviewer),totals)|{
        json!({"day":day,"model":model,"reviewer":reviewer,"totals":totals})
    }).collect();
    Ok(Json(json!({"rows":records})))
}
