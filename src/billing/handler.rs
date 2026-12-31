use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

use super::model::UsageQuery;

pub async fn list_usage(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(query): Query<UsageQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let (records, total) = state.stores.usage.list_usage_records(&query).await?;
    let records: Vec<_> = records
        .iter()
        .map(|record| {
            let mut row = serde_json::json!(record);
            row["settlement_status"] = serde_json::json!(record.settlement_status);
            row["settlement_reason"] = serde_json::json!(record.settlement_reason);
            let known = record.settlement_status != "historical"
                && !matches!(
                    record.settlement_reason.as_str(),
                    "missing_price" | "missing_usage"
                );
            row["due_usd_microcents"] = serde_json::json!(known.then_some(record.due_usd_microcents));
            row["debited_usd_microcents"] = serde_json::json!(
                (record.settlement_status != "historical").then_some(record.debited_usd_microcents)
            );
            row["overage_usd_microcents"] = serde_json::json!(
                (record.settlement_status != "historical").then_some(record.overage_usd_microcents)
            );
            row
        })
        .collect();
    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(20);
    Ok(Json(serde_json::json!({
        "records": records,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

pub async fn get_usage_summary(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(query): Query<UsageQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let summary = state
        .stores
        .usage
        .get_usage_summary(
            query.user_id.as_deref(),
            query.start.as_deref(),
            query.end.as_deref(),
        )
        .await?;
    Ok(Json(serde_json::json!({ "summary": summary })))
}

pub async fn get_user_usage(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(user_id): Path<String>,
    Query(query): Query<UsageQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(20);
    let (records, total) = state
        .stores
        .usage
        .get_user_usage(&user_id, page, page_size)
        .await?;
    Ok(Json(serde_json::json!({
        "records": records,
        "total": total,
        "page": page,
        "page_size": page_size,
    })))
}

pub async fn export_usage_csv(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(query): Query<UsageQuery>,
) -> Result<impl IntoResponse, AppError> {
    let _permit = state
        .runtime
        .limits
        .exports
        .try_acquire()
        .map_err(|_| AppError::PolicyUnavailable)?;
    if let (Some(start), Some(end)) = (&query.start, &query.end) {
        let parse = |s: &str| {
            s.get(..10)
                .and_then(|s| jiff::civil::Date::strptime("%Y-%m-%d", s).ok())
                .ok_or_else(|| AppError::BadRequest("Invalid export date".into()))
        };
        if !(0..=366).contains(&(parse(start)?.duration_until(parse(end)?).as_hours() / 24)) {
            return Err(AppError::BadRequest("Invalid export interval".into()));
        }
    }
    let export_query = UsageQuery {
        settlement_status: query.settlement_status,
        user_id: query.user_id,
        search: query.search,
        model_name: query.model_name,
        start: query.start,
        end: query.end,
        page: None,
        page_size: None,
    };
    let records = state.stores.usage.export_usage_records(&export_query).await?;

    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record([
        "id",
        "user_id",
        "user_name",
        "employee_id",
        "model_name",
        "request_id",
        "input_tokens",
        "output_tokens",
        "cache_hit_tokens",
        "cache_creation_tokens",
        "total_cost",
        "currency",
        "request_timestamp",
        "response_latency_ms",
        "status_code",
        "error_message",
        "created_at",
        "settlement_status",
        "settlement_reason",
        "due_usd_microcents",
        "debited_usd_microcents",
        "overage_usd_microcents",
    ])
    .map_err(|e| AppError::Internal(format!("CSV header error: {}", e)))?;

    for r in &records {
        wtr.write_record([
            &r.id,
            &r.user_id,
            &crate::billing::csv_text(r.user_name.as_deref().unwrap_or("")),
            &crate::billing::csv_text(r.employee_id.as_deref().unwrap_or("")),
            &crate::billing::csv_text(&r.model_name),
            &crate::billing::csv_text(&r.request_id),
            &r.input_tokens.to_string(),
            &r.output_tokens.to_string(),
            &r.cache_hit_tokens.to_string(),
            &r.cache_creation_tokens.to_string(),
            // total_cost_cents holds micro-cents; export the currency amount
            // (micro-cents / 1e8). currency column states USD or CNY.
            &format!("{:.6}", r.total_cost_cents as f64 / 100_000_000.0),
            r.currency.as_deref().unwrap_or("USD"),
            &r.request_timestamp,
            &r.response_latency_ms.map(|v| v.to_string()).unwrap_or_default(),
            &r.status_code.map(|v| v.to_string()).unwrap_or_default(),
            &crate::billing::csv_text(&r.error_message.clone().unwrap_or_default()),
            &r.created_at,
            &crate::billing::csv_text(&r.settlement_status),
            &crate::billing::csv_text(&r.settlement_reason),
            &if r.settlement_status == "historical"
                || matches!(r.settlement_reason.as_str(), "missing_price" | "missing_usage")
            {
                String::new()
            } else {
                r.due_usd_microcents.to_string()
            },
            &if r.settlement_status == "historical" {
                String::new()
            } else {
                r.debited_usd_microcents.to_string()
            },
            &if r.settlement_status == "historical" {
                String::new()
            } else {
                r.overage_usd_microcents.to_string()
            },
        ])
        .map_err(|e| AppError::Internal(format!("CSV write error: {}", e)))?;
    }

    let csv_bytes = wtr
        .into_inner()
        .map_err(|e| AppError::Internal(format!("CSV flush error: {}", e)))?;

    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"usage_export.csv\"",
            ),
        ],
        csv_bytes,
    ))
}
