use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde_json::json;

use crate::application::settings::{self, build_config_response, resolve_key, restart_pending};
use crate::auth::middleware::AdminAuth;
use crate::config::SystemConfigUpdateRequest;
use crate::error::AppError;
use crate::state::AppState;

pub async fn get_system_config(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    let resp = build_config_response(&state);
    Ok(Json(json!({
        "config": resp,
        "restart_required": restart_pending(&state),
    })))
}

pub async fn update_system_config(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(req): Json<SystemConfigUpdateRequest>,
) -> Result<Json<serde_json::Value>, AppError> {
    Ok(Json(settings::save(&state, &admin.admin_id, req).await?))
}

pub async fn test_upstream(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    body: String,
) -> Result<Json<serde_json::Value>, AppError> {
    // Accept clients without a JSON Content-Type, but never log the submitted body.
    #[derive(serde::Deserialize)]
    struct ConnectionTest {
        base_url: Option<String>,
        api_key: Option<String>,
    }
    let req: ConnectionTest = serde_json::from_str(&body)
        .map_err(|_| AppError::BadRequest("Invalid connection test request".into()))?;
    let live = state.runtime.upstream_live.read().unwrap().clone();
    let base_url = req.base_url.as_deref().unwrap_or(&live.base_url);
    let api_key = resolve_key(base_url, req.api_key.as_deref(), &live.base_url, &live.api_key)?;
    if base_url.trim().is_empty() || api_key.trim().is_empty() {
        return Err(AppError::BadRequest(
            "Upstream URL and API key are required".into(),
        ));
    }

    let origin = base_url.trim_end_matches('/');
    let (status, model_count) = probe(&format!("{origin}/v1/models"), api_key).await?;
    tracing::info!(status, "Upstream connection test completed");
    Ok(Json(match model_count {
        Some(count) => json!({
            "ok": true,
            "status": status,
            "model_count": count,
        }),
        None => json!({
            "ok": false,
            "status": status,
            "error": if status == 200 {
                "The address did not return a model list"
            } else {
                "Upstream connection test failed"
            },
        }),
    }))
}

/// Status, and the number of models when the answer really is a model list.
async fn probe(url: &str, api_key: &str) -> Result<(u16, Option<usize>), AppError> {
    use crate::infrastructure::upstream::policy;
    let resp = policy::client(url, policy::Purpose::Model)
        .await?
        .get(url)
        .timeout(std::time::Duration::from_secs(10))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                AppError::UpstreamTimeout
            } else {
                AppError::UpstreamError("Upstream connection failed".into())
            }
        })?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Ok((status, None));
    }
    let count = resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| Some(v.get("data")?.as_array()?.len()));
    Ok((status, count))
}

pub async fn restart_system(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    state
        .stores
        .audit
        .control_event(&admin.admin_id, "restart_system", "restart", "scheduled")
        .await?;
    // Spawn delayed self-exec so the HTTP response flushes first
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        self_restart();
    });

    Ok(Json(json!({ "ok": true, "message": "System is restarting..." })))
}

/// Replace the current process with a new instance of itself (Unix exec).
/// Falls back to std::process::exit(0) if exec fails or on non-Unix platforms.
fn self_restart() {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("Failed to get current exe path: {}, falling back to exit", e);
            std::process::exit(0);
        }
    };
    let args: Vec<String> = std::env::args().collect();

    tracing::info!(exe = %exe.display(), "Self-restarting process");

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(&exe).args(&args[1..]).exec();
        // exec() only returns on error
        tracing::error!("exec failed: {}, falling back to exit", err);
        std::process::exit(1);
    }

    #[cfg(not(unix))]
    {
        // Windows: spawn a new process then exit
        let _ = std::process::Command::new(&exe).args(&args[1..]).spawn();
        std::process::exit(0);
    }
}
