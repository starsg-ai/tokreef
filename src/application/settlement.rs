use crate::{domains::billing::TokenUsage, state::GatewayState};

/// Metadata about the original request, passed to async billing for request_logs.
pub struct RequestMeta {
    pub method: String,
    pub path: String,
    pub is_stream: bool,
    pub message_count: i32,
    pub first_user_message: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_body: Option<String>,
    pub response_body: Option<String>,
    pub first_token_ms: Option<i32>,
}

pub enum Commit {
    Duplicate,
    Applied {
        overage: i64,
        review: Option<&'static str>,
    },
}

pub struct UsageEntry<'a> {
    pub owner_id: &'a str,
    pub user_id: &'a str,
    pub model_name: &'a str,
    pub request_id: &'a str,
    pub usage: TokenUsage,
    pub cost: i64,
    pub due: i64,
    pub review: Option<&'static str>,
    pub currency: &'a str,
    pub latency_ms: i32,
    pub status_code: i32,
    pub error_message: Option<&'a str>,
}
/// Truncate a string to max_chars, respecting char boundaries.
pub(crate) fn truncate(s: &str, max_chars: usize) -> &str {
    if s.len() <= max_chars {
        s
    } else {
        let mut end = max_chars;
        while !s.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        &s[..end]
    }
}
/// Log copies may contain truncated JSON, free text or SSE fragments. Suppress
/// the whole field when it appears to contain credentials, never the client response.
fn redact_log_field<'a>(text: &'a str, secrets: &[&str]) -> &'a str {
    let lower = text.to_ascii_lowercase();
    let sensitive = [
        "authorization:",
        "authorization\"",
        "bearer ",
        "api-key",
        "api_key",
        "apikey",
        "jwt_secret",
        "secret_key",
        "access_token",
        "refresh_token",
        "client_secret",
        "password",
        "set-cookie",
        "cookie:",
        "tokreef_session=",
        "tokreef_handoff=",
        "x-tokreef-service-token",
        "x-tokreef-proof",
        "x-tokreef-csrf",
        "-----begin private key",
    ]
    .iter()
    .any(|marker| lower.contains(marker));
    let token = lower
        .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .any(|word| word.starts_with("sk-") || (word.starts_with("eyj") && word.matches('.').count() == 2));
    if sensitive || token || secrets.iter().any(|s| !s.is_empty() && text.contains(s)) {
        crate::config::SENSITIVE_MASK
    } else {
        text
    }
}

pub(crate) async fn flag(state: &GatewayState, reason: &'static str) -> Result<(), crate::error::AppError> {
    metrics::counter!("tokreef_dispatch_review_total","reason"=>reason).increment(1);
    state
        .stores
        .gateway
        .flag(
            &state.request_id,
            &state.runtime.owner_id,
            reason,
            &state.provider_id,
        )
        .await
        .map_err(|_| {
            tracing::error!(id=%state.request_id,"Review update failed, leaving durable receipt");
            crate::error::AppError::Uncertain(state.request_id.clone())
        })
}

pub(crate) async fn settle(
    state: &GatewayState,
    user_id: &str,
    model_name: &str,
    usage: TokenUsage,
    latency_ms: i32,
    status_code: i32,
    error_message: Option<String>,
    req_meta: Option<RequestMeta>,
) -> Result<(), crate::error::AppError> {
    let started = std::time::Instant::now();
    let request_id = &state.request_id;
    let empty = (200..300).contains(&status_code)
        && [
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_hit_tokens,
            usage.cache_creation_tokens,
            usage.cache_creation_1h_tokens,
        ]
        .iter()
        .all(|v| *v == 0);
    let pricing = get_model_pricing(state, model_name).await;
    let (cost, currency, review) = match pricing {
        Some(p) => (
            usage.cost_microcents(&p),
            p.currency,
            empty.then_some("missing_usage"),
        ),
        None => (0, String::new(), Some("missing_price")),
    };
    if let Some(reason) = review {
        return flag(state, reason).await;
    }
    if status_code >= 400 && !matches!(status_code, 400 | 401 | 403 | 404 | 405 | 413 | 415 | 422 | 429) {
        return flag(state, "transport").await;
    }
    let rate = *state.runtime.usd_to_cny_rate.read().unwrap();
    let due = crate::domains::billing::convert_to_usd_cents(cost, &currency, rate);
    // Avoid copying credentials on the normal path with logging disabled.
    let log_enabled = state.runtime.obs_live.read().unwrap().request_logging_enabled;
    let mut keys = [String::new(), String::new(), String::new()];
    if error_message.is_some() || log_enabled {
        keys[0] = state.runtime.upstream_live.read().unwrap().api_key.clone();
        if let Some(claude) = state.runtime.claude_upstream_live.read().unwrap().as_ref() {
            keys[1] = claude.api_key.clone();
        }
        keys[2] = state.runtime.auth_live.read().unwrap().jwt_secret.clone();
    }
    let debug = log_enabled && state.runtime.debug_active();
    let error_message = error_message.map(|e| {
        if debug {
            e
        } else {
            "Upstream request failed".into()
        }
    });
    let secret_refs = keys.each_ref().map(String::as_str);
    let error_message = error_message
        .as_deref()
        .map(|v| redact_log_field(v, &secret_refs));

    let item = UsageEntry {
        owner_id: &state.runtime.owner_id,
        user_id,
        model_name,
        request_id,
        due,
        review,
        usage,
        cost,
        currency: &currency,
        latency_ms,
        status_code,
        error_message,
    };
    // Keep the financial transaction bounded. Diagnostic logs are independent.
    let start = std::time::Instant::now();
    let writer = state.runtime.settlement_writer.lock().await;
    let acquired = std::time::Instant::now();
    let result = state
        .stores
        .gateway
        .commit_with_registrations(&item, Some(&state.runtime.registrations))
        .await;
    let release = std::time::Instant::now();
    drop(writer);
    metrics::histogram!("tokreef_settlement_writer_wait_seconds").record((acquired - start).as_secs_f64());
    metrics::histogram!("tokreef_settlement_write_seconds").record((release - acquired).as_secs_f64());
    match result {
        Ok(Commit::Duplicate) => return Ok(()),
        Ok(Commit::Applied { overage, review }) => {
            if let Some(reason) = review {
                tracing::warn!(%request_id,reason,"Settlement requires review");
                metrics::counter!("tokreef_settlement_review_total","reason"=>reason).increment(1);
            }
            if overage > 0 {
                tracing::warn!(%request_id,overage,"Overage charged");
            }
        }
        Err(error) => {
            metrics::counter!("tokreef_settlement_review_total","reason"=>"transaction").increment(1);
            tracing::error!(%request_id,%error,"Settlement failed; reconcile before retry");
            return flag(state, "storage").await;
        }
    }
    metrics::histogram!("tokreef_settlement_duration_seconds").record(started.elapsed().as_secs_f64());
    // Record cost metrics
    crate::observability::metrics::record_cost(model_name, cost);

    // Diagnostic writes do not hold the financial transaction.
    if log_enabled {
        if let Some(mut meta) = req_meta {
            if !debug {
                meta.first_user_message = None;
                meta.client_ip = None;
                meta.user_agent = None;
                meta.request_body = None;
                meta.response_body = None;
            }
            for field in [
                &mut meta.first_user_message,
                &mut meta.user_agent,
                &mut meta.client_ip,
                &mut meta.request_body,
                &mut meta.response_body,
            ] {
                if let Some(s) = field {
                    if redact_log_field(s, &secret_refs) != s.as_str() {
                        *s = crate::config::SENSITIVE_MASK.to_owned();
                    }
                }
            }
            let state = state.clone();
            let user_id = user_id.to_owned();
            let model_name = model_name.to_owned();
            let error_message = error_message.map(str::to_owned);
            tokio::spawn(async move {
                let item = UsageEntry {
                    owner_id: &state.runtime.owner_id,
                    request_id: &state.request_id,
                    user_id: &user_id,
                    model_name: &model_name,
                    usage,
                    cost,
                    currency: &currency,
                    due,
                    review,
                    latency_ms,
                    status_code,
                    error_message: error_message.as_deref(),
                };
                if let Err(e) = state.stores.gateway.store_request(&item, &meta).await {
                    tracing::error!("Failed to insert request_log: {}", e);
                }
            });
        }
    }
    Ok(())
}
pub(crate) async fn get_model_pricing(
    state: &GatewayState,
    model_name: &str,
) -> Option<crate::auth::ModelPricing> {
    if let Some(pricing) = state.caches.pricing.get(model_name).await {
        return Some(pricing);
    }

    let pricing = state.stores.gateway.model_price(model_name).await?;
    state
        .caches
        .pricing
        .insert(model_name.to_owned(), pricing.clone())
        .await;
    Some(pricing)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credential_markers_and_live_secrets_are_not_kept_in_log_fields() {
        for value in [
            r#"{"api_key":"sample"}"#,
            "Authorization: Bearer demo",
            "data: {\"access_token\":\"truncated",
            "tokreef_session=demo",
            "tokreef_handoff=demo",
            "X-TokReef-Proof: sample",
            "X-TokReef-CSRF: sample",
            "X-TokReef-Service-Token: sample",
            "sk-tr-test",
            "sk-example",
            "eyJtest.payload.signature",
            "upstream echoed sample-private-value",
        ] {
            assert_eq!(
                redact_log_field(value, &["", "sample-private-value"]),
                crate::config::SENSITIVE_MASK
            );
        }
        assert_eq!(redact_log_field("normal message", &[""]), "normal message");
    }
}
