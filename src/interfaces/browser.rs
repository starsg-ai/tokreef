//! Browser sessions never cross the HTTP boundary as JWTs. SDKs retain bearer authentication.
use crate::application::session::{Session, SessionStore};
use crate::{
    auth::service::{hash_sk, verify_jwt},
    error::AppError,
    state::AppState,
};
use axum::{
    body::{to_bytes, Body},
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::{net::SocketAddr, sync::Arc};
fn value<'a>(h: &'a HeaderMap, n: &str) -> Option<&'a str> {
    h.get(n)?.to_str().ok()
}
fn cookie<'a>(h: &'a HeaderMap, n: &str) -> Option<&'a str> {
    value(h, "cookie")?.split(';').find_map(|p| {
        p.trim()
            .split_once('=')
            .filter(|(k, v)| *k == n && v.len() == 64)
            .map(|(_, v)| v)
    })
}
fn opaque() -> String {
    hex::encode(rand::random::<[u8; 32]>())
}
fn set_cookie(name: &str, v: &str, ttl: u64) -> String {
    let secure = if std::env::var("TOKREEF_PUBLIC_ORIGIN").is_ok_and(|s| !s.is_empty()) {
        "; Secure"
    } else {
        ""
    };
    format!("{name}={v}; Path=/; Max-Age={ttl}; HttpOnly; SameSite=Lax{secure}")
}
fn denied() -> AppError {
    AppError::Unauthorized("Session expired".into())
}
fn forbidden() -> AppError {
    AppError::Forbidden("Untrusted browser request".into())
}
fn origin(h: &HeaderMap) -> Result<String, AppError> {
    let host = value(h, "host").ok_or_else(forbidden)?;
    let expected = if let Some(site) = std::env::var("TOKREEF_PUBLIC_ORIGIN").ok().filter(|s| !s.is_empty()) {
        if site != format!("https://{host}") {
            return Err(forbidden());
        }
        site
    } else {
        let authority = host
            .parse::<axum::http::uri::Authority>()
            .map_err(|_| forbidden())?;
        if !matches!(authority.host(), "localhost" | "127.0.0.1" | "[::1]") {
            return Err(forbidden());
        }
        format!("http://{host}")
    };
    if value(h, "origin").is_some_and(|v| v != expected)
        || value(h, "sec-fetch-site").is_some_and(|v| !matches!(v, "same-origin" | "none"))
    {
        return Err(forbidden());
    }
    Ok(expected)
}
fn digest(sid: &str) -> String {
    hash_sk(&format!("session:{sid}"))
}
fn csrf(sid: &str) -> String {
    hash_sk(&format!("csrf:{sid}"))
}

async fn issue(store: &dyn SessionStore, mut s: Session) -> Result<Response, AppError> {
    let id = opaque();
    s.profile["csrf"] = json!(csrf(&id));
    let response = Json(s.profile.clone());
    store.issue(digest(&id), s).await?;
    Ok((
        [(header::SET_COOKIE, set_cookie("tokreef_session", &id, 28800))],
        response,
    )
        .into_response())
}
async fn validate(state: &AppState, s: &Session) -> Result<(), AppError> {
    let c = &s.claims;
    if c.exp <= crate::tz::unix_seconds()
        || s.key_id != hash_sk(&state.runtime.auth_live.read().unwrap().jwt_secret)
    {
        return Err(denied());
    }
    if c.role == "user" {
        if Some(state.stores.credentials.version(&c.sub).await?) != c.auth_version {
            return Err(denied());
        }
    } else {
        let a = state
            .stores
            .identity
            .find_admin_by_id(&c.sub)
            .await
            .map_err(|_| AppError::PolicyUnavailable)?
            .ok_or_else(denied)?;
        if a.is_active == 0 || a.role != c.role || c.auth_version != Some(a.auth_version) {
            return Err(denied());
        }
    }
    Ok(())
}
pub async fn exchange(State(state): State<Arc<AppState>>, h: HeaderMap) -> Result<Response, AppError> {
    origin(&h)?;
    if value(&h, "x-tokreef-session") != Some("browser") {
        return Err(forbidden());
    }
    let ticket = cookie(&h, "tokreef_handoff").ok_or_else(denied)?;
    let store = state.runtime.sessions.as_ref();
    let s = store.consume(&digest(ticket)).await?.ok_or_else(denied)?;
    validate(&state, &s).await?;
    let mut r = issue(store, s).await?;
    r.headers_mut().append(
        header::SET_COOKIE,
        set_cookie("tokreef_handoff", "", 0).parse().unwrap(),
    );
    Ok(r)
}
pub async fn current(State(state): State<Arc<AppState>>, h: HeaderMap) -> Result<Json<Value>, AppError> {
    origin(&h)?;
    let id = cookie(&h, "tokreef_session").ok_or_else(denied)?;
    let s = state
        .runtime
        .sessions
        .fetch(&digest(id))
        .await?
        .ok_or_else(denied)?;
    validate(&state, &s).await?;
    Ok(Json(s.profile))
}
pub async fn logout(State(state): State<Arc<AppState>>, h: HeaderMap) -> Result<Response, AppError> {
    origin(&h)?;
    if let Some(id) = cookie(&h, "tokreef_session") {
        if value(&h, "x-tokreef-csrf") != Some(csrf(id).as_str()) {
            return Err(forbidden());
        }
        state.runtime.sessions.revoke(&digest(id)).await?;
    }
    Ok((
        [(header::SET_COOKIE, set_cookie("tokreef_session", "", 0))],
        StatusCode::NO_CONTENT,
    )
        .into_response())
}
pub fn throttled(seconds: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, seconds.to_string())],
        Json(json!({"error":{"code":"rate_limited","message":"Too many requests"}})),
    )
        .into_response()
}
pub fn trusted_peer(req: &Request) -> bool {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|peer| {
            std::env::var("TOKREEF_TRUSTED_PROXY_IPS")
                .unwrap_or_default()
                .split(',')
                .any(|s| s.trim().parse::<std::net::IpAddr>().ok() == Some(peer.0.ip()))
        })
}

pub async fn guard(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let path = req.uri().path().to_owned();
    let store = state.runtime.sessions.as_ref();
    if path == "/metrics" {
        let key = value(req.headers(), "authorization")
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or_default();
        if !crate::observability::metrics::authorized(key) {
            return Err(AppError::NotFound("Not found".into()));
        }
    }
    if path == "/sso/login" && !trusted_peer(&req) {
        return Err(forbidden());
    }
    let login = matches!(
        path.as_str(),
        "/admin/v1/auth/login" | "/user/login" | "/sso/login" | "/sso/web-login"
    );
    let h = req.headers();
    let mode = value(h, "x-tokreef-session").unwrap_or("").to_string();
    let browser = login && (!mode.is_empty() || h.contains_key("origin") || h.contains_key("sec-fetch-site"));
    let sid = cookie(h, "tokreef_session").map(str::to_owned);
    if browser {
        let expected = origin(h)?;
        if !matches!(mode.as_str(), "browser" | "handoff")
            || req.method() != Method::GET && value(h, "origin") != Some(expected.as_str())
        {
            return Err(forbidden());
        }
    }
    if !login && (path.starts_with("/admin/v1/") || path.starts_with("/user/v1/")) {
        if let Some(id) = &sid {
            let expected = origin(h)?;
            if h.contains_key("authorization") {
                return Err(forbidden());
            }
            if req.method() != Method::GET
                && (value(h, "origin") != Some(expected.as_str())
                    || value(h, "x-tokreef-csrf") != Some(csrf(id).as_str()))
            {
                return Err(forbidden());
            }
            if let Some(s) = store.fetch(&digest(id)).await? {
                if s.claims.exp <= crate::tz::unix_seconds()
                    || s.key_id != hash_sk(&state.runtime.auth_live.read().unwrap().jwt_secret)
                {
                    return Err(denied());
                }
                req.extensions_mut().insert(s.claims);
            }
        }
    }
    if protected(req.method(), &path) {
        let proof = value(req.headers(), "x-tokreef-proof").ok_or_else(forbidden)?;
        let expected = binding(req.headers(), req.method().as_str(), &path)?;
        if store.take_proof(&digest(proof)).await? != Some(expected) {
            return Err(forbidden());
        }
    }
    let sensitive = login
        || path == "/admin/v1/users" && req.method() == Method::POST
        || path.ends_with("/confirm")
        || path.ends_with("/change-password")
        || path.ends_with("/keys")
        || path.ends_with("/rotate-key")
        || path.ends_with("/revoke-key")
        || path.ends_with("/reveal")
        || path == "/sso/exchange"
        || path.ends_with("/activate")
        || req.method() == Method::DELETE;
    let mut attempts = Vec::new();
    if sensitive {
        let ip = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|v| v.0.ip().to_string())
            .unwrap_or_default();
        let mut subject = sid
            .clone()
            .or_else(|| value(req.headers(), "authorization").map(str::to_owned));
        if matches!(path.as_str(), "/admin/v1/auth/login" | "/user/login") {
            let (parts, body) = req.into_parts();
            let bytes = to_bytes(body, 16384)
                .await
                .map_err(|_| AppError::BadRequest("Login body too large".into()))?;
            if let Ok(data) = serde_json::from_slice::<Value>(&bytes) {
                subject = data[if path == "/user/login" {
                    "employee_id"
                } else {
                    "username"
                }]
                .as_str()
                .map(str::to_owned)
            }
            req = Request::from_parts(parts, Body::from(bytes));
        }
        for (k, limit) in [
            (Some(format!("peer:{ip}")), 30),
            (
                subject.map(|v| format!("{}:{v}", if login { path.as_str() } else { "proof" })),
                5,
            ),
        ] {
            if let Some(k) = k {
                let key = hash_sk(&k);
                if store.blocked(&key, limit).await? {
                    return Ok(throttled(300));
                }
                attempts.push((key, limit));
            }
        }
    }
    let _permit = if sensitive {
        match state.runtime.limits.passwords.try_acquire() {
            Ok(p) => Some(p),
            Err(_) => return Ok(throttled(1)),
        }
    } else {
        None
    };
    let brand_actor = if path.starts_with("/admin/v1/branding/") && req.method() != Method::GET {
        use axum::extract::FromRequestParts;
        let (mut parts, body) = req.into_parts();
        let actor = crate::auth::middleware::AdminAuth::from_request_parts(&mut parts, &state)
            .await?
            .admin_id;
        req = Request::from_parts(parts, body);
        state
            .stores
            .audit
            .control_event(&actor, "branding", &path, "requested")
            .await?;
        Some(actor)
    } else {
        None
    };
    let response = next.run(req).await;
    if let Some(actor) = brand_actor {
        state
            .stores
            .audit
            .control_event(
                &actor,
                "branding",
                &path,
                if response.status().is_success() {
                    "applied"
                } else {
                    "failed"
                },
            )
            .await?;
    }
    for (key, limit) in attempts {
        if response.status().is_client_error() {
            store.failed(key).await?;
        } else if limit == 5 && response.status().is_success() {
            store.clear(&key).await?;
        }
    }
    if login && response.status() == StatusCode::UNAUTHORIZED {
        return Err(AppError::Unauthorized("Invalid credentials".into()));
    }
    if !browser || !response.status().is_success() {
        return Ok(response);
    }
    let bytes = to_bytes(response.into_body(), 65536)
        .await
        .map_err(|_| denied())?;
    let mut profile: Value = serde_json::from_slice(&bytes).map_err(|_| denied())?;
    let token = profile
        .as_object_mut()
        .and_then(|o| o.remove("token"))
        .ok_or_else(denied)?;
    let secret = state.runtime.auth_live.read().unwrap().jwt_secret.clone();
    let claims = verify_jwt(token.as_str().ok_or_else(denied)?, &secret)?;
    let session = Session {
        claims,
        profile,
        key_id: hash_sk(&secret),
    };
    if let Some(id) = sid {
        store.revoke(&digest(&id)).await?;
    }
    if mode == "handoff" {
        let ticket = opaque();
        store.handoff(digest(&ticket), session).await?;
        return Ok((
            [(header::SET_COOKIE, set_cookie("tokreef_handoff", &ticket, 60))],
            Json(json!({"ok":true})),
        )
            .into_response());
    }
    issue(store, session).await
}

#[derive(serde::Deserialize)]
pub(super) struct Confirmation {
    method: String,
    path: String,
    password: String,
}

fn protected(method: &Method, path: &str) -> bool {
    method != Method::GET
        && (matches!(
            path,
            "/admin/v1/system-config"
                | "/admin/v1/system-config/review-test"
                | "/admin/v1/system/restart"
                | "/admin/v1/auditors"
        ) || path.starts_with("/admin/v1/auditors/")
            || path.starts_with("/admin/v1/settlement-intents/")
            || path.starts_with("/admin/v1/branding/"))
}

fn binding(h: &HeaderMap, method: &str, path: &str) -> Result<String, AppError> {
    let id = cookie(h, "tokreef_session")
        .or_else(|| value(h, "authorization"))
        .ok_or_else(denied)?;
    Ok(hash_sk(&format!("{method}\n{path}\n{id}")))
}

pub(super) async fn confirm(
    State(state): State<Arc<AppState>>,
    admin: crate::auth::middleware::AdminAuth,
    h: HeaderMap,
    Json(input): Json<Confirmation>,
) -> Result<Json<Value>, AppError> {
    let account = state
        .stores
        .identity
        .find_admin_by_id(&admin.admin_id)
        .await?
        .ok_or_else(denied)?;
    let method = input.method.parse().map_err(|_| forbidden())?;
    if !protected(&method, &input.path)
        || account.role != "super_admin"
        || account.is_active == 0
        || !crate::auth::service::verify_password(&input.password, &account.password_hash)?
    {
        return Err(AppError::Forbidden("Confirmation required".into()));
    }
    let proof = opaque();
    let bound = binding(&h, &input.method, &input.path)?;
    state.runtime.sessions.approve(digest(&proof), bound).await?;
    Ok(Json(json!({"proof":proof})))
}
