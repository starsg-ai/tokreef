use axum::{extract::State, http::HeaderMap, Json};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;

use crate::auth::service::create_user_jwt;
use crate::error::AppError;
use crate::state::AppState;

/// GET /sso/config — public, returns SSO configuration for frontend.
pub async fn sso_config_handler(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let sso = state.runtime.sso_live.read().unwrap().clone();
    let exchange_enabled = state.runtime.sso_exchange_live.read().unwrap().enabled;
    Json(serde_json::json!({
        "enabled": sso.enabled,
        "login_url": if sso.login_url.is_empty() { None } else { Some(sso.login_url) },
        "logout_url": if sso.logout_url.is_empty() { None } else { Some(sso.logout_url) },
        "logout_method": sso.logout_method,
        "logout_redirect": sso.logout_redirect,
        "logout_return_url": if sso.logout_return_url.trim().is_empty() { "/login".to_string() } else { sso.logout_return_url },
        "logout_button": sso.logout_button,
        "exchange_enabled": exchange_enabled,
    }))
}

/// GET /sso/login — reads employee ID from gateway-injected header, matches user, issues JWT.
pub async fn sso_login_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let sso = state.runtime.sso_live.read().unwrap().clone();
    if matches!(
        sso.header_name.to_ascii_lowercase().as_str(),
        "authorization"
            | "cookie"
            | "host"
            | "x-tokreef-session"
            | "x-tokreef-proof"
            | "x-tokreef-csrf"
            | "x-tokreef-service-token"
    ) {
        return Err(AppError::Forbidden("Invalid identity header".into()));
    }
    if !sso.enabled {
        return Err(AppError::BadRequest("SSO is not enabled".into()));
    }

    let employee_id = headers
        .get(&sso.header_name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            tracing::warn!(header = %sso.header_name, "SSO login: trusted header missing or empty");
            AppError::Unauthorized(format!("SSO header '{}' not found in request", sso.header_name))
        })?;

    let user = state
        .stores
        .employees
        .find_user_by_employee_id(&employee_id)
        .await?
        .ok_or_else(|| {
            tracing::warn!("SSO login: employee not registered");
            AppError::Unauthorized(
                "Your account has not been registered. Please contact your administrator.".into(),
            )
        })?;

    if !user.is_active {
        tracing::warn!("SSO login: account deactivated");
        return Err(AppError::Unauthorized("Your account has been deactivated".into()));
    }
    tracing::info!("SSO login: success");

    let jwt = state.runtime.auth_live.read().unwrap().clone();
    let token = create_user_jwt(
        &user.id,
        &user.name,
        user.auth_version,
        None,
        &jwt.jwt_secret,
        jwt.jwt_expire_hours,
    )?;

    Ok(Json(serde_json::json!({
        "token": token,
        "user": {
            "id": user.id,
            "name": user.name,
            "email": user.email,
            "employee_id": user.employee_id,
            "department": user.department,
            "business_unit": user.business_unit,
            "team": user.team,
        }
    })))
}

#[derive(Deserialize)]
pub struct UserLoginRequest {
    pub employee_id: String,
    pub api_key: String,
}

/// POST /user/login — login with employee_id + API key (sk-tr-*).
pub async fn user_login_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<UserLoginRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Find user by employee_id
    let user = state
        .stores
        .employees
        .find_user_by_employee_id(&req.employee_id)
        .await?
        .ok_or_else(|| {
            tracing::warn!("User login: unknown employee_id");
            AppError::Unauthorized("Invalid employee ID or API key".into())
        })?;

    if !user.is_active {
        tracing::warn!("User login: account deactivated");
        return Err(AppError::Unauthorized("Your account has been deactivated".into()));
    }

    let (sk_user_id, version) =
        crate::application::identity::authenticate(state.stores.credentials.as_ref(), &req.api_key).await?;
    if sk_user_id != user.id {
        tracing::warn!("User login: API key belongs to another user");
        return Err(AppError::Unauthorized("Invalid employee ID or API key".into()));
    }
    tracing::info!("User login: success");

    let jwt = state.runtime.auth_live.read().unwrap().clone();
    let token = create_user_jwt(
        &user.id,
        &user.name,
        version,
        None,
        &jwt.jwt_secret,
        jwt.jwt_expire_hours,
    )?;

    Ok(Json(serde_json::json!({
        "token": token,
        "user": {
            "id": user.id,
            "name": user.name,
            "email": user.email,
            "employee_id": user.employee_id,
            "department": user.department,
            "business_unit": user.business_unit,
            "team": user.team,
        }
    })))
}

// ---------------------------------------------------------------------------
// SSO exchange: customer token → API-Key
// ---------------------------------------------------------------------------

/// Treat an explicit JSON `null` the same as a missing field (`#[serde(default)]`
/// alone only covers missing) — customer SSOs commonly return `"email": null`.
fn null_to_empty<'de, D>(d: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// User info contract the customer SSO must return (format defined by us).
#[derive(Debug, Deserialize)]
pub struct SsoUserInfo {
    #[serde(default)]
    pub auth_time: Option<i64>,
    pub employee_id: String,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub email: String,
    #[serde(default, deserialize_with = "null_to_empty")]
    pub name: String,
    #[serde(default)]
    pub business_unit: Option<String>,
    #[serde(default)]
    pub department: Option<String>,
    #[serde(default)]
    pub team: Option<String>,
}

/// Pick only the whitelisted request headers to forward to the customer SSO.
/// Header lookup is case-insensitive; non-UTF-8 values are skipped.
pub fn filter_forward_headers(headers: &HeaderMap, whitelist: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for name in whitelist {
        if let Some(val) = headers.get(name) {
            if let Ok(s) = val.to_str() {
                out.push((name.clone(), s.to_string()));
            }
        }
    }
    out
}

/// Map a non-2xx status from the customer SSO onto our error response:
/// - `401` → `401` (token invalid)
/// - anything else (incl. `5xx`) → `500` (SSO-side failure)
pub fn sso_error_from_status(status: reqwest::StatusCode) -> AppError {
    if status.as_u16() == 401 {
        AppError::Unauthorized("SSO token invalid".into())
    } else {
        AppError::SsoUpstreamError(format!("Customer SSO returned {}", status.as_u16()))
    }
}

pub use crate::infrastructure::sqlite::provision::provision_user;
/// Call the customer SSO (forwarding only whitelisted headers) and parse the
/// returned user info. Shared by `/sso/exchange` and `/sso/web-login`.
async fn resolve_sso_user(
    cfg: &crate::config::SsoExchangeConfig,
    headers: &HeaderMap,
) -> Result<SsoUserInfo, AppError> {
    if !cfg.enabled {
        return Err(AppError::BadRequest("SSO exchange is not enabled".into()));
    }
    if cfg.exchange_url.trim().is_empty() {
        return Err(AppError::Internal(
            "sso_exchange.exchange_url is not configured".into(),
        ));
    }

    // Outbound GET to the customer SSO, forwarding only whitelisted headers.
    use crate::infrastructure::upstream::policy;
    let client = policy::client(&cfg.exchange_url, policy::Purpose::Sso).await?;
    let mut rb = client
        .get(&cfg.exchange_url)
        .timeout(Duration::from_secs(cfg.timeout_secs));
    let forwarded = filter_forward_headers(headers, &cfg.forward_headers);
    let forwarded_names: Vec<&str> = forwarded.iter().map(|(n, _)| n.as_str()).collect();
    tracing::info!(
        forwarded_headers = ?forwarded_names,
        "SSO exchange: calling customer SSO"
    );
    for (name, value) in forwarded {
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "host"
                | "connection"
                | "content-length"
                | "transfer-encoding"
                | "x-tokreef-session"
                | "x-tokreef-proof"
                | "x-tokreef-csrf"
                | "x-tokreef-service-token"
                | "proxy-authorization"
        ) {
            continue;
        }
        let value = if name.eq_ignore_ascii_case("cookie") {
            value
                .split(';')
                .map(str::trim)
                .filter(|p| !p.starts_with("tokreef_session=") && !p.starts_with("tokreef_handoff="))
                .collect::<Vec<_>>()
                .join("; ")
        } else {
            value
        };
        rb = rb.header(name, value);
    }

    let start = std::time::Instant::now();
    let resp = rb.send().await.map_err(|e| {
        if e.is_timeout() {
            tracing::warn!(
                timeout_secs = cfg.timeout_secs,
                "SSO exchange: customer SSO timed out"
            );
            AppError::UpstreamTimeout
        } else {
            tracing::warn!("SSO exchange: request to customer SSO failed");
            AppError::SsoUpstreamError("SSO request failed".into())
        }
    })?;

    let status = resp.status();
    if !status.is_success() {
        tracing::warn!(
            status = status.as_u16(),
            elapsed_ms = start.elapsed().as_millis() as u64,
            "SSO exchange: customer SSO returned non-success status"
        );
        // Map the customer SSO status onto our response (no user is provisioned).
        return Err(sso_error_from_status(status));
    }

    let info: SsoUserInfo = resp.json().await.map_err(|_| {
        tracing::warn!("SSO exchange: customer SSO response is not valid user info JSON");
        AppError::SsoUpstreamError("Invalid SSO user info".into())
    })?;
    if info.employee_id.trim().is_empty() {
        tracing::warn!("SSO exchange: customer SSO user info missing employee_id");
        return Err(AppError::SsoUpstreamError(
            "SSO user info missing employee_id".into(),
        ));
    }
    tracing::info!(
        employee_id = %info.employee_id,
        elapsed_ms = start.elapsed().as_millis() as u64,
        "SSO exchange: resolved user info from customer SSO"
    );
    Ok(info)
}

/// POST /sso/exchange — read token from headers, call customer SSO to resolve
/// user info, then find-or-create the user and return its API-Key.
pub async fn sso_exchange_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let expected = std::env::var("TOKREEF_SSO_CALLER_SHA256").unwrap_or_default();
    let caller = headers
        .get("x-tokreef-service-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if caller.is_empty() || crate::auth::service::hash_sk(caller) != expected {
        return Err(AppError::Forbidden("Trusted service credentials required".into()));
    }
    let mut headers = headers;
    headers.remove("x-tokreef-service-token");
    let cfg = state.runtime.sso_exchange_live.read().unwrap().clone();
    let info = resolve_sso_user(&cfg, &headers).await?;

    let user = state
        .stores
        .identity
        .provision_user(info, &cfg.default_email_domain)
        .await?;

    let api_key = state
        .stores
        .credentials
        .reveal(&user.id, user.auth_version, "sso_exchange")
        .await?;
    Ok(Json(serde_json::json!({
        "api_key": api_key,
        "user": user,
    })))
}

/// GET /sso/web-login — validate the browser's SSO credential (e.g. cookie)
/// via the customer SSO, find-or-create the user, and issue a web-session JWT.
pub async fn sso_web_login_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let cfg = state.runtime.sso_exchange_live.read().unwrap().clone();
    let info = resolve_sso_user(&cfg, &headers).await?;

    let recent = info.auth_time;
    let user = state
        .stores
        .identity
        .provision_user(info, &cfg.default_email_domain)
        .await?;

    let jwt = state.runtime.auth_live.read().unwrap().clone();
    let token = create_user_jwt(
        &user.id,
        &user.name,
        user.auth_version,
        recent,
        &jwt.jwt_secret,
        jwt.jwt_expire_hours,
    )?;

    Ok(Json(serde_json::json!({
        "token": token,
        "user": {
            "id": user.id,
            "name": user.name,
            "email": user.email,
            "employee_id": user.employee_id,
            "department": user.department,
            "business_unit": user.business_unit,
            "team": user.team,
        }
    })))
}
