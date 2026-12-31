use crate::{
    config::{UpstreamConfig, SENSITIVE_MASK},
    domains::review::*,
    error::AppError,
};
use serde_json::{json, Value};

pub fn defaults() -> Value {
    let mut result = json!({});
    for p in [Profile::General, Profile::Gemini] {
        for lang in ["en", "zh"] {
            result[format!("{}.{lang}", p.name())] = json!(Template::builtin(p, lang == "zh"));
        }
    }
    result
}

fn bad() -> AppError {
    AppError::BadRequest("Invalid reviewer configuration".into())
}

fn check_endpoint(
    client: &dyn super::Reviewer,
    e: &mut Endpoint,
    old: Option<&Endpoint>,
    active: bool,
) -> Result<(), AppError> {
    if !(100..=30000).contains(&e.timeout_ms)
        || !(4096..=4194304).contains(&e.max_bytes)
        || ![e.block_threshold, e.allow_threshold]
            .iter()
            .all(|v| *v > 0.0 && *v <= 1.0)
        || (e.allow_only && e.protocol == Protocol::Openai)
        || [e.input_cents_per_million, e.output_cents_per_million]
            .iter()
            .flatten()
            .any(|n| *n < 0)
        || e.model.len() > 256
        || e.model.chars().any(|c| c.is_whitespace() || c.is_control())
        || (active && e.model.is_empty())
    {
        return Err(bad());
    }
    for (name, t) in &e.templates {
        if !matches!(
            name.as_str(),
            "general.zh" | "general.en" | "gemini.zh" | "gemini.en"
        ) || [&t.instructions, &t.block, &t.allow, &t.unclear]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 32768)
        {
            return Err(bad());
        }
    }
    if !active && e.model.is_empty() && e.base_url.is_empty() && e.api_key.is_empty() {
        return Ok(());
    }
    if e.reuse_upstream {
        e.base_url.clear();
        e.api_key.clear();
    } else {
        if e.base_url.is_empty() && (active || !e.api_key.is_empty()) {
            return Err(bad());
        }
        client.validate(&e.base_url)?;
        if e.api_key == SENSITIVE_MASK {
            let old = old
                .filter(|v| {
                    !v.reuse_upstream
                        && !v.api_key.is_empty()
                        && v.protocol == e.protocol
                        && v.base_url.trim_end_matches('/') == e.base_url.trim_end_matches('/')
                })
                .ok_or_else(bad)?;
            e.api_key = old.api_key.clone()
        } else if e.api_key.is_empty()
            && old.is_some_and(|v| !v.api_key.is_empty() && v.base_url != e.base_url)
        {
            return Err(AppError::BadRequest(
                "Enter a new reviewer key for the new address".into(),
            ));
        }
    }
    Ok(())
}
pub fn prepare(
    client: &dyn super::Reviewer,
    cfg: &mut ReviewConfig,
    old: &ReviewConfig,
) -> Result<(), AppError> {
    if !(1..=512).contains(&cfg.max_inflight)
        || cfg.queue_capacity > 4096
        || !(1..=2).contains(&cfg.concurrency)
        || !(1..=64).contains(&cfg.max_calls)
        || !(100..=60000).contains(&cfg.total_ms)
        || !matches!(cfg.language.as_str(), "zh" | "en")
    {
        return Err(bad());
    }
    check_endpoint(
        client,
        &mut cfg.primary,
        Some(&old.primary),
        cfg.mode != Mode::Rules,
    )?;
    if let Some(e) = &mut cfg.fallback {
        check_endpoint(client, e, old.fallback.as_ref(), true)?;
    }
    if let Some(e) = &mut cfg.media {
        if e.protocol != Protocol::Decision {
            return Err(bad());
        }
        check_endpoint(client, e, old.media.as_ref(), true)?;
    }
    Ok(())
}
pub fn resolved(cfg: &ReviewConfig, up: &UpstreamConfig) -> Result<ReviewConfig, AppError> {
    let mut copy = cfg.clone();
    for e in [&mut copy.primary]
        .into_iter()
        .chain(copy.fallback.iter_mut())
        .chain(copy.media.iter_mut())
    {
        if e.reuse_upstream {
            if up.base_url.is_empty() {
                return Err(bad());
            }
            e.base_url = up.base_url.clone();
            e.api_key = up.api_key.clone();
        }
    }
    Ok(copy)
}
