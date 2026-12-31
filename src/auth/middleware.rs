use async_trait::async_trait;
use axum::{extract::FromRequestParts, http::request::Parts};
use std::sync::Arc;

use crate::error::AppError;

use super::service::verify_jwt;
use crate::state::AppState;

/// Extractor for proxy authentication via secret key (Bearer token).
#[derive(Debug, Clone)]
pub struct ProxyAuth {
    pub version: i64,
    pub user_id: String,
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for ProxyAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Self, Self::Rejection> {
        if let Some(auth) = parts.extensions.remove::<ProxyAuth>() {
            return Ok(auth);
        }
        let token = extract_proxy_token(parts)?;

        let (user_id, version) =
            crate::application::identity::authenticate(state.stores.credentials.as_ref(), &token).await?;
        Ok(ProxyAuth { user_id, version })
    }
}

/// Extractor for admin authentication via JWT Bearer token.
#[derive(Debug, Clone)]
pub struct AdminAuth {
    pub admin_id: String,
    pub username: String,
    pub role: String,
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for AdminAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Self, Self::Rejection> {
        let claims = match parts.extensions.get::<super::service::JwtClaims>() {
            Some(c) => c.clone(),
            None => verify_jwt(
                &extract_bearer_token(parts)?,
                &state.runtime.auth_live.read().unwrap().jwt_secret,
            )?,
        };
        if !matches!(claims.role.as_str(), "super_admin" | "admin" | "auditor") {
            return Err(AppError::Forbidden("Admin access required".into()));
        }
        let account = state
            .stores
            .identity
            .find_admin_by_id(&claims.sub)
            .await
            .map_err(|_| AppError::PolicyUnavailable)?
            .filter(|account| {
                account.is_active != 0
                    && account.role == claims.role
                    && claims.auth_version == Some(account.auth_version)
            })
            .ok_or_else(|| AppError::Unauthorized("Account is disabled or role changed".into()))?;
        let path = parts
            .extensions
            .get::<axum::extract::OriginalUri>()
            .map(|uri| uri.0.path())
            .unwrap_or_else(|| parts.uri.path());
        if !role_allows(&account.role, &parts.method, path) {
            return Err(AppError::Forbidden("Read-only audit account".into()));
        }
        Ok(AdminAuth {
            admin_id: claims.sub,
            username: claims.username,
            role: claims.role,
        })
    }
}

/// Audit access is explicitly limited to read APIs; new endpoints default to denied.
pub fn role_allows(role: &str, method: &axum::http::Method, path: &str) -> bool {
    let Some(route) = path.strip_prefix("/admin/v1/") else {
        return false;
    };
    let pieces: Vec<_> = route.split('/').collect();
    let p = pieces.as_slice();
    let m = method.as_str();
    if !matches!(role, "super_admin" | "admin" | "auditor") {
        return false;
    }
    if m == "POST" && route == "auth/change-password" {
        return true;
    }
    if m == "GET"
        && matches!(
            p,
            ["users"]
                | ["models"]
                | ["models", _]
                | ["usage" | "settlement-intents" | "review-stats"]
                | ["usage", "summary" | "export"]
                | ["usage", "users", _]
                | [
                    "stats",
                    "overview" | "models" | "users" | "trends" | "departments" | "quota-alerts"
                ]
                | ["stats", "models" | "users", _]
                | ["pricing" | "request-logs" | "audit-log"]
                | ["quotas", "global"]
                | ["quotas", "users", _]
        )
        || m == "GET" && matches!(p,["users",id] if *id!="import")
    {
        return true;
    }
    if role == "auditor" {
        return false;
    }
    if matches!(
        (m, p),
        (
            "POST",
            ["users"]
                | ["users", "import"]
                | ["import", "orgs" | "members"]
                | ["grants"]
                | ["grants", "transfer"]
                | ["org", "memberships" | "nodes"]
                | ["org", "nodes", _, "move"]
                | ["model-access", "users", _, "models" | "apply-preset"]
                | ["model-access", "presets"]
                | ["model-access", "presets", _, "items"]
        ) | ("PATCH", ["users", _])
            | (
                "DELETE",
                ["org", "memberships"]
                    | ["model-access", "users", _, "models", _]
                    | ["model-access", "presets", _]
                    | ["model-access", "presets", _, "items", _]
            )
            | (
                "GET",
                ["users", "import", "history"]
                    | ["users", "import", _, "result"]
                    | ["org", "members" | "nodes"]
                    | ["org", "nodes", "flat"]
                    | ["org", "nodes", _, "subtree" | "members" | "managers"]
                    | ["org", "users", _, "nodes"]
                    | ["grants"]
                    | ["grants", "users", _, "remaining"]
                    | ["grants", "nodes", _, "allocatable"]
                    | ["model-access", "users", _, "models"]
                    | ["model-access", "presets"]
                    | ["model-access", "presets", _, "items"]
            )
    ) {
        return true;
    }
    role == "super_admin"
        && matches!(
            (m, p),
            ("GET", ["auditors" | "system-config"])
                | (
                    "PUT",
                    ["system-config" | "pricing"] | ["quotas", "global"] | ["branding", "theme"]
                )
                | (
                    "POST",
                    ["auth", "confirm"]
                        | ["system-config", "review-test"]
                        | ["settlement-intents", _, "close"]
                        | ["auditors" | "models"]
                        | ["models", "sync"]
                        | ["models", _, "enable" | "disable"]
                        | ["system", "test-upstream" | "restart"]
                        | ["users", _, "activate" | "rotate-key" | "revoke-key"]
                        | ["users", "import", _, "keys"]
                        | ["branding", "logo" | "favicon" | "theme"]
                        | ["org", "nodes", _, "managers"]
                        | ["import", "managers"]
                        | ["grants", _, "void"]
                )
                | (
                    "DELETE",
                    ["users", _]
                        | ["branding", "logo" | "favicon" | "theme"]
                        | ["org", "nodes", _, "managers", _]
                )
                | ("PATCH", ["models" | "auditors", _])
        )
}

/// Extractor for regular user authentication via JWT Bearer token (role="user").
#[derive(Debug, Clone)]
pub struct UserAuth {
    pub version: i64,
    pub recent_auth: Option<i64>,
    pub user_id: String,
    pub name: String,
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for UserAuth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &Arc<AppState>) -> Result<Self, Self::Rejection> {
        let claims = match parts.extensions.get::<super::service::JwtClaims>() {
            Some(c) => c.clone(),
            None => verify_jwt(
                &extract_bearer_token(parts)?,
                &state.runtime.auth_live.read().unwrap().jwt_secret,
            )?,
        };
        if claims.role != "user" {
            return Err(AppError::Forbidden("User access required".into()));
        }
        let version = state.stores.credentials.version(&claims.sub).await?;
        if claims.auth_version != Some(version) {
            return Err(AppError::Unauthorized("Session expired".into()));
        }
        Ok(UserAuth {
            version,
            recent_auth: claims.recent_auth,
            user_id: claims.sub,
            name: claims.username,
        })
    }
}

/// Extract a Bearer token from the Authorization header.
fn extract_bearer_token(parts: &Parts) -> Result<String, AppError> {
    let header_value = parts
        .headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Unauthorized("Missing Authorization header".into()))?;

    let token = header_value
        .strip_prefix("Bearer ")
        .ok_or_else(|| AppError::Unauthorized("Invalid Authorization header format".into()))?;

    if token.is_empty() {
        return Err(AppError::Unauthorized("Empty Bearer token".into()));
    }

    Ok(token.to_string())
}

/// Extract proxy auth token from either:
/// 1. Authorization: Bearer <token>  (OpenAI convention)
/// 2. x-api-key: <token>             (Anthropic convention)
fn extract_proxy_token(parts: &Parts) -> Result<String, AppError> {
    // Try Authorization: Bearer first
    if let Some(auth_header) = parts.headers.get("authorization").and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth_header.strip_prefix("Bearer ") {
            if !token.is_empty() {
                return Ok(token.to_string());
            }
        }
    }

    // Try x-api-key header (Anthropic convention)
    if let Some(api_key) = parts.headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        if !api_key.is_empty() {
            return Ok(api_key.to_string());
        }
    }

    Err(AppError::Unauthorized(
        "Missing Authorization or x-api-key header".into(),
    ))
}
