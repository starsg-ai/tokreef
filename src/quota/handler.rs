use axum::extract::{Path, State};
use axum::Json;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

pub async fn get_global_quota(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, AppError> {
    let config = state.stores.budget.get_global_config().await?;
    Ok(Json(serde_json::json!({
        "default_monthly_microcents": config.default_monthly_microcents,
        "reset_day_of_month": config.reset_day_of_month,
        "usd_to_cny_rate": config.usd_to_cny_rate,
        "display_currency": config.display_currency,
    })))
}

pub async fn update_global_quota(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<super::model::QuotaConfig>,
) -> Result<Json<serde_json::Value>, AppError> {
    if req.default_monthly_microcents < 0
        || !(1..=28).contains(&req.reset_day_of_month)
        || !req.usd_to_cny_rate.is_finite()
        || req.usd_to_cny_rate <= 0.0
        || !matches!(req.display_currency.as_str(), "USD" | "CNY")
    {
        return Err(AppError::BadRequest(
            "Invalid budget template or currency settings".into(),
        ));
    }
    if _admin.role != "super_admin" {
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    let rate = req.usd_to_cny_rate;
    let display_currency = req.display_currency.as_str();
    state
        .stores
        .budget
        .update_global_config(
            &_admin.admin_id,
            req.default_monthly_microcents,
            req.reset_day_of_month,
            rate,
            display_currency,
        )
        .await?;
    *state.runtime.usd_to_cny_rate.write().unwrap() = rate;
    *state.runtime.display_currency.write().unwrap() = display_currency.to_string();
    Ok(Json(serde_json::json!({
        "message": "Global quota config updated",
        "default_monthly_microcents": req.default_monthly_microcents,
        "reset_day_of_month": req.reset_day_of_month,
        "usd_to_cny_rate": rate,
        "display_currency": display_currency,
    })))
}

pub async fn get_user_quota(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(user_id): Path<String>,
) -> Result<Json<crate::user::model::UserQuotaInfo>, AppError> {
    Ok(Json(state.stores.budget.summary(&user_id).await?))
}
