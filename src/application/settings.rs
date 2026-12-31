use crate::infrastructure::upstream::policy::{validate, Purpose};
use std::path::Path;
pub trait ConfigFile: Send + Sync {
    fn read(&self, path: &Path) -> Result<toml::Table, AppError>;
    fn save(&self, path: &Path, table: &toml::Table) -> Result<(), AppError>;
    fn snapshot(&self, path: &Path) -> Option<toml::Value>;
}
use crate::config::{
    AuthConfigView, ServerConfigView, SystemConfigResponse, SystemConfigUpdateRequest, SENSITIVE_MASK,
};
use crate::error::AppError;
use crate::state::{AppState, ObsFlags};

use serde_json::json;
/// Whether a restart is still owed, i.e. the logging settings now on disk
/// differ from the ones the tracing subscriber was built from at startup.
///
/// Derived from persisted state rather than latched per-save, so reverting a
/// log level back to the running value clears the flag instead of leaving a
/// stale "restart required" banner until the page is reloaded.
pub(crate) fn restart_pending(state: &AppState) -> bool {
    let boot = &state.runtime.config.observability.logging;
    let path = state.runtime.config.config_override_path();
    let saved = state.file.snapshot(&path);
    let logging = saved
        .as_ref()
        .and_then(|v| v.get("observability"))
        .and_then(|o| o.get("logging"));
    let field = |name: &str, fallback: &str| -> String {
        logging
            .and_then(|l| l.get(name))
            .and_then(|v| v.as_str())
            .unwrap_or(fallback)
            .to_string()
    };
    field("level", &boot.level) != boot.level || field("format", &boot.format) != boot.format
}

fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else {
        SENSITIVE_MASK.to_owned()
    }
}

/// The request builder removes trailing slashes before appending a path.
/// Otherwise a stored credential must stay bound to its original destination.
pub(crate) fn resolve_key<'a>(
    url: &str,
    submitted: Option<&'a str>,
    saved_url: &str,
    saved_key: &'a str,
) -> Result<&'a str, AppError> {
    let same_target = url.trim_end_matches('/') == saved_url.trim_end_matches('/');
    match submitted {
        Some(key) if key != SENSITIVE_MASK && !key.trim().is_empty() => Ok(key),
        _ if !same_target => Err(AppError::BadRequest(
            "Enter an API key for the new upstream URL".into(),
        )),
        Some(SENSITIVE_MASK) | None if !saved_key.is_empty() => Ok(saved_key),
        Some("") if saved_key.is_empty() => Ok(""),
        _ => Err(AppError::BadRequest("An API key is required".into())),
    }
}

/// Mask only the response copies. Live configuration and TOML keep the real values.
pub(crate) fn build_config_response(state: &AppState) -> SystemConfigResponse {
    let cfg = &state.runtime.config;
    let mut upstream = state.runtime.upstream_live.read().unwrap().clone();
    upstream.api_key = mask_secret(&upstream.api_key);
    let mut claude_upstream = state.runtime.claude_upstream_live.read().unwrap().clone();
    if let Some(claude) = &mut claude_upstream {
        claude.api_key = mask_secret(&claude.api_key);
    }
    let auth_live = state.runtime.auth_live.read().unwrap();

    SystemConfigResponse {
        upstream,
        claude_upstream,
        review: state.runtime.review.config.read().unwrap().public(),
        review_defaults: super::review::config::defaults(),
        security: crate::config::SecurityConfig {
            anti_distillation_enabled: state.runtime.guard_default(),
        },
        auth: AuthConfigView {
            jwt_secret: mask_secret(&auth_live.jwt_secret),
            jwt_expire_hours: auth_live.jwt_expire_hours,
        },
        sso: state.runtime.sso_live.read().unwrap().clone(),
        sso_exchange: state.runtime.sso_exchange_live.read().unwrap().clone(),
        observability: {
            let obs_flags = state.runtime.obs_live.read().unwrap();
            let mut obs = cfg.observability.clone();
            obs.request_logging_enabled = obs_flags.request_logging_enabled;
            obs.debug_mode = state.runtime.debug_active();
            obs.first_message_max_chars = obs_flags.first_message_max_chars;
            obs.error_detail_max_chars = obs_flags.error_detail_max_chars;
            obs
        },
        storage: {
            let mut stg = cfg.storage.clone();
            stg.retention = state.runtime.retention_live.read().unwrap().clone();
            stg
        },
        server: ServerConfigView {
            proxy_addr: cfg.server.proxy_addr.clone(),
            admin_addr: cfg.server.admin_addr.clone(),
            timezone: cfg.server.timezone.clone(),
        },
        database: cfg.database.clone(),
    }
}

pub async fn save(
    state: &AppState,
    admin_id: &str,
    req: SystemConfigUpdateRequest,
) -> Result<serde_json::Value, AppError> {
    let cfg = &state.runtime.config;
    let path = cfg.config_override_path();

    // Serialize the whole read-modify-write below. Two admins saving different
    // tabs at once would otherwise have the later write drop the earlier
    // section from disk while its live value stays applied in memory.
    let _write_guard = state.runtime.config_write_lock.lock().await;

    // Read existing override file (or empty table)
    let mut table = state.file.read(&path)?;
    // Signals the admin's own session was invalidated by a secret rotation.
    let mut jwt_secret_rotated = false;

    // Each section is merged into the TOML table first and only applied to the
    // live state after the file write succeeds, so a failed write can never
    // leave the process running config that isn't on disk.
    let mut pending_upstream = None;
    let mut pending_claude_upstream = None;
    let mut pending_auth = None;
    let mut pending_sso = None;
    let mut pending_exchange = None;
    let mut pending_obs = None;
    let mut pending_retention = None;

    // Merge upstream — hot-reloadable (restore sensitive fields if masked)
    if let Some(mut upstream) = req.upstream {
        validate(&upstream.base_url, Purpose::Model)?;
        let live = state.runtime.upstream_live.read().unwrap();
        upstream.api_key = resolve_key(
            &upstream.base_url,
            Some(&upstream.api_key),
            &live.base_url,
            &live.api_key,
        )?
        .to_owned();
        let mut stored = upstream.clone();
        if std::env::var_os("TOKREEF_UPSTREAM_KEY_FILE").is_some() {
            if stored.api_key != live.api_key {
                return Err(AppError::Forbidden("Secret managed by deployment".into()));
            }
            stored.api_key.clear();
        }
        let val = toml::Value::try_from(&stored)
            .map_err(|e| AppError::Internal(format!("Failed to serialize upstream: {}", e)))?;
        table.insert("upstream".into(), val);
        pending_upstream = Some(upstream);
    }

    // Merge claude_upstream — hot-reloadable
    if let Some(mut claude_upstream) = req.claude_upstream {
        validate(&claude_upstream.base_url, Purpose::Model)?;
        let live = state.runtime.claude_upstream_live.read().unwrap();
        let (url, key) = live
            .as_ref()
            .map(|c| (c.base_url.as_str(), c.api_key.as_str()))
            .unwrap_or_default();
        claude_upstream.api_key = resolve_key(
            &claude_upstream.base_url,
            Some(&claude_upstream.api_key),
            url,
            key,
        )?
        .to_owned();
        let mut stored = claude_upstream.clone();
        if std::env::var_os("TOKREEF_CLAUDE_KEY_FILE").is_some() {
            if stored.api_key != key {
                return Err(AppError::Forbidden("Secret managed by deployment".into()));
            }
            stored.api_key.clear();
        }
        let val = toml::Value::try_from(&stored)
            .map_err(|e| AppError::Internal(format!("Failed to serialize claude_upstream: {}", e)))?;
        table.insert("claude_upstream".into(), val);
        pending_claude_upstream = Some(claude_upstream);
    }

    // Merge auth — hot-reloadable. Rotating jwt_secret invalidates every
    // already-issued token the moment it lands, including the caller's own.
    if let Some(mut auth_update) = req.auth {
        if auth_update.jwt_secret.trim().is_empty() {
            return Err(AppError::BadRequest("JWT secret cannot be empty".into()));
        }
        if auth_update.jwt_secret == SENSITIVE_MASK {
            auth_update.jwt_secret = state.runtime.auth_live.read().unwrap().jwt_secret.clone();
        }
        let external = std::env::var_os("TOKREEF_JWT_SECRET_FILE").is_some();
        jwt_secret_rotated = auth_update.jwt_secret != state.runtime.auth_live.read().unwrap().jwt_secret;
        // Merge into the existing table rather than replacing it. A fresh map
        // would drop init_admin_username / init_admin_password from the file,
        // and on a later boot against an empty DB the initial admin would be
        // silently recreated from the defaults.
        let mut auth_table = table
            .get("auth")
            .and_then(|v| v.as_table())
            .cloned()
            .unwrap_or_default();
        auth_table.insert(
            "jwt_secret".into(),
            toml::Value::String(if external {
                String::new()
            } else {
                auth_update.jwt_secret.clone()
            }),
        );
        auth_table.insert(
            "jwt_expire_hours".into(),
            toml::Value::Integer(auth_update.jwt_expire_hours),
        );
        table.insert("auth".into(), toml::Value::Table(auth_table));
        if jwt_secret_rotated && auth_update.jwt_secret.len() < 32 {
            return Err(AppError::BadRequest("JWT secret requires 32 bytes".into()));
        }
        if external && jwt_secret_rotated {
            return Err(AppError::Forbidden("Secret managed by deployment".into()));
        }
        if !(1..=168).contains(&auth_update.jwt_expire_hours) {
            return Err(AppError::BadRequest("Invalid session lifetime".into()));
        }
        pending_auth = Some(crate::auth::AuthLive {
            jwt_secret: auth_update.jwt_secret,
            jwt_expire_hours: auth_update.jwt_expire_hours,
        });
    }

    // Merge SSO — hot-reloadable
    if let Some(sso) = req.sso {
        let val = toml::Value::try_from(&sso)
            .map_err(|e| AppError::Internal(format!("Failed to serialize sso: {}", e)))?;
        table.insert("sso".into(), val);
        pending_sso = Some(sso);
    }

    // Merge SSO exchange — hot-reloadable
    if let Some(sso_exchange) = req.sso_exchange {
        if sso_exchange.enabled {
            validate(&sso_exchange.exchange_url, Purpose::Sso)?;
        }
        let val = toml::Value::try_from(&sso_exchange)
            .map_err(|e| AppError::Internal(format!("Failed to serialize sso_exchange: {}", e)))?;
        table.insert("sso_exchange".into(), val);
        pending_exchange = Some(sso_exchange);
    }

    // Merge observability — flags are hot-reloadable, subscriber setup is not.
    // The restart flag is derived from the persisted file afterwards, not
    // latched here, so reverting a log level clears it.
    if let Some(mut obs) = req.observability {
        pending_obs = Some(ObsFlags {
            request_logging_enabled: obs.request_logging_enabled,
            debug_mode: obs.debug_mode,
            first_message_max_chars: obs.first_message_max_chars,
            error_detail_max_chars: obs.error_detail_max_chars,
        });
        obs.debug_mode = false;
        let val = toml::Value::try_from(&obs)
            .map_err(|e| AppError::Internal(format!("Failed to serialize observability: {}", e)))?;
        table.insert("observability".into(), val);
    }

    // Merge storage — hot-reloadable
    if let Some(storage) = req.storage {
        let val = toml::Value::try_from(&storage)
            .map_err(|e| AppError::Internal(format!("Failed to serialize storage: {}", e)))?;
        table.insert("storage".into(), val);
        pending_retention = Some(storage.retention);
    }

    if let Some(security) = req.security {
        let val = toml::Value::try_from(security)
            .map_err(|_| AppError::Internal("Failed to serialize security settings".into()))?;
        table.insert("security".into(), val);
    }

    let changed = pending_upstream.is_some() || pending_claude_upstream.is_some() || req.security.is_some();
    let old = state.runtime.review.config.read().unwrap().clone();
    let mut next = req.review;
    if let Some(cfg) = &mut next {
        super::review::config::prepare(state.runtime.review.client.as_ref(), cfg, &old)?;
        table.insert(
            "review".into(),
            toml::Value::try_from(&*cfg).map_err(|_| AppError::Internal("Invalid review settings".into()))?,
        );
    }
    let active = next.as_ref().unwrap_or(&old);
    if active.mode != crate::domains::review::Mode::Rules && (changed || next.is_some()) {
        let up = pending_upstream
            .clone()
            .unwrap_or_else(|| state.runtime.upstream_live.read().unwrap().clone());
        let effective = super::review::config::resolved(active, &up)?;
        let uses_upstream = [&active.primary]
            .into_iter()
            .chain(active.fallback.iter())
            .chain(active.media.iter())
            .any(|e| e.reuse_upstream);
        if active != old.as_ref() || (uses_upstream && pending_upstream.is_some()) {
            super::review::probe(state, &effective).await?;
        }
    }

    // Write back
    state
        .stores
        .audit
        .control_event(admin_id, "update_system_config", "config", "requested")
        .await?;
    if let Err(e) = state.file.save(&path, &table) {
        state
            .stores
            .audit
            .control_event(admin_id, "update_system_config", "config", "failed")
            .await?;
        return Err(e);
    }
    // Persisted — now swap it into the running process.
    if let Some(security) = req.security {
        state.runtime.anti_distillation.store(
            security.anti_distillation_enabled,
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    if let Some(v) = pending_upstream {
        *state.runtime.upstream_live.write().unwrap() = v;
    }
    if let Some(v) = pending_claude_upstream {
        *state.runtime.claude_upstream_live.write().unwrap() = Some(v);
    }
    if let Some(v) = pending_auth {
        *state.runtime.auth_live.write().unwrap() = v;
    }
    if let Some(v) = pending_exchange {
        *state.runtime.sso_exchange_live.write().unwrap() = v;
    }
    if let Some(v) = pending_sso {
        *state.runtime.sso_live.write().unwrap() = v;
    }
    if let Some(v) = pending_obs {
        *state.runtime.debug_until.write().unwrap() = v
            .debug_mode
            .then(|| std::time::Instant::now() + std::time::Duration::from_secs(900));
        *state.runtime.obs_live.write().unwrap() = v;
    }
    if let Some(v) = pending_retention {
        *state.runtime.retention_live.write().unwrap() = v;
    }

    if let Some(cfg) = next.filter(|new| new != old.as_ref()) {
        state.runtime.review.replace(cfg)
    } else if changed {
        state.runtime.review.replace((*old).clone())
    }
    if state
        .stores
        .audit
        .control_event(admin_id, "update_system_config", "config", "applied")
        .await
        .is_err()
    {
        tracing::error!("Configuration applied but completion audit unavailable");
        return Err(AppError::PolicyUnavailable);
    }
    // Return the config now in effect
    let resp = build_config_response(state);

    Ok(json!({
        "ok": true,
        "restart_required": restart_pending(state),
        "jwt_secret_rotated": jwt_secret_rotated,
        "config": resp,
    }))
}
