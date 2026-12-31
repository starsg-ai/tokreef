pub mod handler;
pub mod repository;

use axum::{routing::get, Router};
use std::sync::Arc;

use crate::state::AppState;

/// Build statistics admin routes (nested under `/admin/v1/stats`).
pub fn stats_router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/overview", get(handler::overview))
        .route("/models", get(handler::model_ranking))
        .route("/models/:id", get(handler::model_detail))
        .route("/users", get(handler::user_ranking))
        .route("/users/:id", get(handler::user_detail))
        .route("/trends", get(handler::trends))
        .route("/departments", get(handler::department_stats))
        .route("/quota-alerts", get(handler::quota_alerts))
}

pub mod model;
