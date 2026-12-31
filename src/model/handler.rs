use axum::extract::{Path, State};
use axum::Json;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

use super::model::{CreateModelRequest, PricingConfigResponse, UpdateModelRequest, UpdatePricingRequest};

pub async fn list_public_models(
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, AppError> {
    let models = state.stores.models.public_models().await?;
    Ok(Json(serde_json::json!({ "models": models })))
}

pub async fn create_model(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateModelRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    if !matches!(
        (
            req.input_price_per_million_tokens_cents,
            req.output_price_per_million_tokens_cents
        ),
        (Some(0..), Some(0..))
    ) {
        return Err(AppError::BadRequest(
            "Specify both prices, including zero for a free model".into(),
        ));
    }
    if !req.cache_prices.is_valid() {
        return Err(AppError::BadRequest("Cache prices cannot be negative".into()));
    }
    let currency = req.currency.as_deref().unwrap_or("USD");
    if !matches!(currency, "USD" | "CNY") {
        return Err(AppError::BadRequest("Model currency must be USD or CNY".into()));
    }
    let model_name = req.model_name.clone();
    let model = state
        .stores
        .models
        .create_model(
            &req.model_name,
            req.display_name.as_deref(),
            req.upstream_model_id.as_deref(),
            req.input_price_per_million_tokens_cents.unwrap_or(0),
            req.output_price_per_million_tokens_cents.unwrap_or(0),
            currency,
            req.cache_prices,
            req.prompt_guard_policy,
            req.prompt_guard_profile,
        )
        .await?;
    state
        .stores
        .audit
        .write_audit_log(
            &admin.admin_id,
            "create_model",
            "model",
            &model.id,
            Some(&model_name),
        )
        .await;
    Ok(Json(serde_json::json!({ "model": model })))
}

pub async fn list_models(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, AppError> {
    let models = state.stores.models.list_models().await?;
    let review=state.runtime.review.config.read().unwrap().clone();
    Ok(Json(serde_json::json!({
        "models": models,
        "anti_distillation_enabled": state.runtime.guard_default(),
        "review_mode": review.mode,
        "review_enforcement": review.enforcement
    })))
}

pub async fn get_model(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let model = state
        .stores
        .models
        .find_model_by_id(&id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Model with id {} not found", id)))?;
    Ok(Json(serde_json::json!({ "model": model })))
}

pub async fn update_model(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(mut req): Json<UpdateModelRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    if req.cache_prices.is_some_and(|prices| !prices.is_valid()) {
        return Err(AppError::BadRequest("Cache prices cannot be negative".into()));
    }
    if req.input_price_per_million_tokens_cents.is_some_and(|p| p < 0)
        || req.output_price_per_million_tokens_cents.is_some_and(|p| p < 0)
    {
        return Err(AppError::BadRequest("Model prices cannot be negative".into()));
    }
    if let Some(currency) = req.currency.as_deref() {
        if !matches!(currency, "USD" | "CNY") {
            return Err(AppError::BadRequest("Model currency must be USD or CNY".into()));
        }
        let current = state
            .stores
            .models
            .find_model_by_id(&id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Model with id {} not found", id)))?;
        let saved = current.currency.as_deref().filter(|value| !value.is_empty()).unwrap_or("USD");
        req.expected_currency.get_or_insert_with(|| saved.to_owned());
        if currency == saved {
            req.currency = None;
        } else if req.is_enabled == Some(true)
            || req.input_price_per_million_tokens_cents.is_none()
            || req.output_price_per_million_tokens_cents.is_none()
        {
            return Err(AppError::BadRequest(
                "Keep the model disabled and supply both prices when changing currency".into(),
            ));
        }
    }
    state.stores.models.update_model(&id, &req).await?;
    let model = state
        .stores
        .models
        .find_model_by_id(&id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Model with id {} not found", id)))?;
    // Invalidate caches so proxy picks up the change immediately. The upstream
    // model ID is cached together with the price.
    state.caches.model.invalidate(&model.model_name).await;
    state.caches.pricing.invalidate(&model.model_name).await;
    state
        .stores
        .audit
        .write_audit_log(&admin.admin_id, "update_model", "model", &id, None)
        .await;
    Ok(Json(serde_json::json!({ "model": model })))
}

pub async fn enable_model(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    state.stores.models.enable_model(&id).await?;
    if let Some(model) = state.stores.models.find_model_by_id(&id).await? {
        state.caches.model.invalidate(&model.model_name).await;
    }
    state
        .stores
        .audit
        .write_audit_log(&admin.admin_id, "enable_model", "model", &id, None)
        .await;
    Ok(Json(serde_json::json!({ "message": "Model enabled" })))
}

pub async fn disable_model(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    state.stores.models.disable_model(&id).await?;
    if let Some(model) = state.stores.models.find_model_by_id(&id).await? {
        state.caches.model.invalidate(&model.model_name).await;
    }
    state
        .stores
        .audit
        .write_audit_log(&admin.admin_id, "disable_model", "model", &id, None)
        .await;
    Ok(Json(serde_json::json!({ "message": "Model disabled" })))
}

pub async fn get_pricing(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
) -> Result<Json<PricingConfigResponse>, AppError> {
    let pricing = state.stores.models.get_pricing_config().await?;
    Ok(Json(PricingConfigResponse {
        base_input_price_per_million_cents: pricing.base_input_price_per_million_cents,
        base_output_price_per_million_cents: pricing.base_output_price_per_million_cents,
        cache_hit_price_ratio: pricing.cache_hit_price_ratio,
        cache_creation_price_ratio: pricing.cache_creation_price_ratio,
    }))
}

pub async fn update_pricing(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<UpdatePricingRequest>,
) -> Result<Json<PricingConfigResponse>, AppError> {
    state
        .stores
        .models
        .update_pricing_config(
            req.base_input_price_per_million_cents,
            req.base_output_price_per_million_cents,
            req.cache_hit_price_ratio,
            req.cache_creation_price_ratio,
        )
        .await?;
    // Invalidate pricing cache so new ratios take effect immediately
    state.caches.pricing.invalidate_all().await;
    Ok(Json(PricingConfigResponse {
        base_input_price_per_million_cents: req.base_input_price_per_million_cents,
        base_output_price_per_million_cents: req.base_output_price_per_million_cents,
        cache_hit_price_ratio: req.cache_hit_price_ratio,
        cache_creation_price_ratio: req.cache_creation_price_ratio,
    }))
}
