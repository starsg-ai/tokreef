use crate::{
    auth, billing, grant, import, manager, model, model_access, observability, org, proxy, quota,
    state::AppState, statistics, system_config, user,
};
mod branding;
pub(crate) mod browser;
mod intents;
pub(crate) mod limits;
mod logs;
mod review;
mod session;
use branding::*;
use logs::*;
use session::*;
use std::sync::Arc;

use axum::{
    middleware,
    routing::{delete, get, patch, post, put},
    Router,
};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
// ─────────────────────────────────────────────
// Proxy Router (:8080)
// ─────────────────────────────────────────────

pub fn build_proxy_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/v1/chat/completions", post(proxy::handler::chat_completions))
        .route("/v1/completions", post(proxy::handler::completions))
        .route("/v1/embeddings", post(proxy::handler::embeddings))
        .route("/v1/models", get(proxy::handler::list_models))
        // Also accept without /v1 prefix for clients that append /v1 themselves
        .route("/chat/completions", post(proxy::handler::chat_completions))
        .route("/completions", post(proxy::handler::completions))
        .route("/embeddings", post(proxy::handler::embeddings))
        .route("/models", get(proxy::handler::list_models))
        // Claude/Anthropic Messages API
        .route("/v1/messages", post(proxy::handler::claude_messages))
        .route("/messages", post(proxy::handler::claude_messages))
        // OpenAI Responses API (Codex CLI with wire_api = "responses")
        .route("/v1/responses", post(proxy::handler::responses))
        .route("/responses", post(proxy::handler::responses))
        // Path used when Codex client base_url contains "/openai/v1"
        .route("/openai/v1/responses", post(proxy::handler::responses))
        // Bedrock-style endpoints
        .route(
            "/model/:model_id/invoke-with-response-stream",
            post(proxy::handler::claude_bedrock_invoke_stream),
        )
        .route(
            "/model/:model_id/invoke",
            post(proxy::handler::claude_bedrock_invoke),
        )
        // Agent self-service: quota balance + token usage (API-key auth)
        .route("/v1/me/usage", get(user::portal::get_agent_usage))
        .route("/me/usage", get(user::portal::get_agent_usage))
        .route("/health", get(health_check))
        .layer(axum::extract::DefaultBodyLimit::max(limits::body_limit()))
        .layer(middleware::from_fn_with_state(state.clone(), limits::proxy))
        .layer(middleware::from_fn(observability::middleware::peer_ip_middleware))
        .layer(middleware::from_fn(
            observability::middleware::request_id_middleware,
        ))
        .layer(TraceLayer::new_for_http().make_span_with(observability::middleware::make_tracing_span))
        .layer(
            CorsLayer::new()
                .allow_origin(
                    std::env::var("TOKREEF_PROXY_ORIGINS")
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|v| reqwest::Url::parse(v.trim()).ok())
                        .filter(|v| matches!(v.scheme(), "https" | "http"))
                        .filter_map(|v| {
                            v.origin()
                                .ascii_serialization()
                                .parse::<axum::http::HeaderValue>()
                                .ok()
                        })
                        .collect::<Vec<_>>(),
                )
                .allow_methods([axum::http::Method::GET, axum::http::Method::POST])
                .allow_headers([
                    axum::http::header::CONTENT_TYPE,
                    axum::http::header::AUTHORIZATION,
                    axum::http::HeaderName::from_static("x-api-key"),
                    axum::http::HeaderName::from_static("anthropic-version"),
                    axum::http::HeaderName::from_static("anthropic-beta"),
                ]),
        )
        .with_state(state)
}

// ─────────────────────────────────────────────
// Admin Router (:8081)
// ─────────────────────────────────────────────

pub fn build_admin_router(state: Arc<AppState>) -> Router {
    let stats_routes = statistics::stats_router();

    Router::new()
        .route("/legal/license",get(||async{include_str!("../../LICENSE")}))
        .route("/legal/notice",get(||async{include_str!("../../NOTICE")}))
        .route("/legal/third-party",get(||async{include_str!("../../THIRD_PARTY_NOTICES.md")}))
        .route("/legal/rust",get(||async{include_str!("../../licenses/Rust.txt")}))
        .route("/legal/web",get(||async{include_str!("../../licenses/Web.txt")}))
        .route("/legal/trademarks",get(||async{include_str!("../../TRADEMARKS.md")}))
        .route("/session/current",get(browser::current))
        .route("/session/logout",post(browser::logout))
        .layer(axum::extract::DefaultBodyLimit::max(16384))
        // Auth
        .route("/admin/v1/auth/confirm",post(browser::confirm))
        .route("/admin/v1/auth/login", post(admin_login_handler))
        // Handoff-cookie → session exchange (public; auth is the cookie itself)
        .route("/admin/v1/auth/session", get(crate::interfaces::browser::exchange))
        .route("/admin/v1/auth/change-password", post(change_password_handler))
        .route(
            "/admin/v1/auditors",
            get(auth::accounts::list).post(auth::accounts::create),
        )
        .route("/admin/v1/auditors/:id", patch(auth::accounts::set_active))
        // SSO (public)
        .route("/sso/config", get(auth::sso::sso_config_handler))
        .route("/sso/login", get(auth::sso::sso_login_handler))
        // SSO exchange: customer token → API-Key (public; gated by sso_exchange.enabled)
        .route("/sso/exchange", post(auth::sso::sso_exchange_handler))
        // SSO web login: browser SSO credential → web-session JWT (public; gated by sso_exchange.enabled)
        .route("/sso/web-login", get(auth::sso::sso_web_login_handler))
        // User login (public, API key)
        .route("/user/login", post(auth::sso::user_login_handler))
        // Public model list (no auth)
        .route("/public/v1/models", get(model::handler::list_public_models))
        // User portal (UserAuth protected)
        .route("/user/v1/me", get(user::portal::get_me))
        .route("/user/v1/me/api-key/reveal", post(user::portal::reveal))
        .route("/user/v1/usage", get(user::portal::get_my_usage))
        .route("/user/v1/usage/summary", get(user::portal::get_my_usage_summary))
        // Manager portal with subtree authorization via org_node_manager
        .route("/user/v1/manager/nodes", get(manager::my_nodes))
        .route("/user/v1/manager/subtree", get(manager::subtree))
        .route("/user/v1/manager/nodes/:id/detail", get(manager::node_detail))
        .route("/user/v1/manager/members", get(manager::my_members))
        .route(
            "/user/v1/manager/presets",
            get(manager::list_presets).post(manager::create_preset),
        )
        .route("/user/v1/manager/presets/:id", delete(manager::delete_preset))
        .route(
            "/user/v1/manager/presets/:id/items",
            get(manager::list_preset_items).post(manager::add_preset_item),
        )
        .route(
            "/user/v1/manager/presets/:id/items/:model",
            delete(manager::remove_preset_item),
        )
        .route("/user/v1/manager/grants", post(manager::allocate))
        .route(
            "/user/v1/manager/users/:user_id/models",
            get(manager::get_member_models).post(manager::add_member_model),
        )
        .route(
            "/user/v1/manager/users/:user_id/models/:model",
            delete(manager::remove_member_model),
        )
        .route(
            "/user/v1/manager/users/:user_id/usage",
            get(manager::get_member_usage),
        )
        .route(
            "/user/v1/manager/users/:user_id/grants",
            get(manager::get_member_grants),
        )
        .route(
            "/user/v1/manager/users/:user_id/apply-preset",
            post(manager::apply_preset),
        )
        // Users
        .merge(user::routes())
        // Models
        .route("/admin/v1/models", get(model::handler::list_models))
        .route("/admin/v1/models", post(model::handler::create_model))
        .route("/admin/v1/models/:id", get(model::handler::get_model))
        .route("/admin/v1/models/:id", patch(model::handler::update_model))
        .route("/admin/v1/models/:id/enable", post(model::handler::enable_model))
        .route(
            "/admin/v1/models/:id/disable",
            post(model::handler::disable_model),
        )
        // Pricing
        .route("/admin/v1/pricing", get(model::handler::get_pricing))
        .route("/admin/v1/pricing", put(model::handler::update_pricing))
        // Quotas
        .route("/admin/v1/quotas/global", get(quota::handler::get_global_quota))
        .route(
            "/admin/v1/quotas/global",
            put(quota::handler::update_global_quota),
        )
        .route(
            "/admin/v1/quotas/users/:user_id",
            get(quota::handler::get_user_quota),
        )
        // Admin organization budgets, grants, models, presets and imports
        // Org tree
        .route("/admin/v1/org/members", get(org::handler::list_all_members))
        .route(
            "/admin/v1/org/nodes",
            get(org::handler::list_children).post(org::handler::create_node),
        )
        .route("/admin/v1/org/nodes/flat", get(org::handler::list_all_nodes))
        .route("/admin/v1/org/nodes/:id/subtree", get(org::handler::get_subtree))
        .route(
            "/admin/v1/org/nodes/:id/members",
            get(org::handler::get_node_members),
        )
        .route("/admin/v1/org/nodes/:id/move", post(org::handler::move_node))
        .route(
            "/admin/v1/org/nodes/:id/managers",
            get(org::handler::list_managers).post(org::handler::add_manager),
        )
        .route(
            "/admin/v1/org/nodes/:id/managers/:user_id",
            delete(org::handler::remove_manager),
        )
        .route(
            "/admin/v1/org/memberships",
            post(org::handler::add_membership).delete(org::handler::remove_membership),
        )
        .route(
            "/admin/v1/org/users/:user_id/nodes",
            get(org::handler::list_user_nodes),
        )
        // Budget grants
        .route(
            "/admin/v1/grants",
            get(grant::handler::list_owner_grants).post(grant::handler::allocate),
        )
        .route(
            "/admin/v1/grants/users/:user_id/remaining",
            get(grant::handler::user_remaining),
        )
        .route(
            "/admin/v1/grants/nodes/:node_id/allocatable",
            get(grant::handler::node_allocatable),
        )
        .route(
            "/admin/v1/grants/transfer",
            post(grant::handler::transfer_user_org),
        )
        .route(
            "/admin/v1/grants/:grant_id/void",
            post(grant::handler::void_grant),
        )
        // Model lists and presets
        .route(
            "/admin/v1/model-access/users/:user_id/models",
            get(model_access::handler::get_user_models).post(model_access::handler::add_user_model),
        )
        .route(
            "/admin/v1/model-access/users/:user_id/models/:model",
            delete(model_access::handler::remove_user_model),
        )
        .route(
            "/admin/v1/model-access/users/:user_id/apply-preset",
            post(model_access::handler::apply_preset),
        )
        .route(
            "/admin/v1/model-access/presets",
            get(model_access::handler::list_presets).post(model_access::handler::create_preset),
        )
        .route(
            "/admin/v1/model-access/presets/:id",
            delete(model_access::handler::delete_preset),
        )
        .route(
            "/admin/v1/model-access/presets/:id/items",
            get(model_access::handler::list_preset_items).post(model_access::handler::add_preset_item),
        )
        .route(
            "/admin/v1/model-access/presets/:id/items/:model",
            delete(model_access::handler::remove_preset_item),
        )
        // Bulk imports
        .route("/admin/v1/import/orgs", post(import::handler::import_orgs))
        .route("/admin/v1/import/members", post(import::handler::import_members))
        .route(
            "/admin/v1/import/managers",
            post(import::handler::import_managers),
        )
        // Usage / Billing
        .route("/admin/v1/settlement-intents",get(intents::list))
        .route("/admin/v1/settlement-intents/:id/close",post(intents::close))
        .route("/admin/v1/usage", get(billing::handler::list_usage))
        .route(
            "/admin/v1/usage/summary",
            get(billing::handler::get_usage_summary),
        )
        .route(
            "/admin/v1/usage/users/:user_id",
            get(billing::handler::get_user_usage),
        )
        .route("/admin/v1/usage/export", get(billing::handler::export_usage_csv))
        // Statistics
        .nest("/admin/v1/stats", stats_routes)
        .route("/admin/v1/system-config/review-test",post(review::preview))
        .route("/admin/v1/review-stats",get(review::daily))
        // System config
        .route(
            "/admin/v1/system-config",
            get(system_config::handler::get_system_config).put(system_config::handler::update_system_config),
        )
        .route(
            "/admin/v1/system/test-upstream",
            post(system_config::handler::test_upstream),
        )
        .route(
            "/admin/v1/system/restart",
            post(system_config::handler::restart_system),
        )
        // Audit log
        .route("/admin/v1/audit-log", get(list_audit_log_handler))
        // Request logs
        .route("/admin/v1/request-logs", get(list_request_logs_handler))
        // Branding (public — no auth)
        .route("/branding/logo", get(branding_logo_handler))
        // Branding (admin)
        .route(
            "/admin/v1/branding/logo",
            post(upload_branding_logo_handler).delete(delete_branding_logo_handler),
        )
        // Branding theme (public — no auth)
        .route("/branding/theme", get(branding_theme_handler))
        // Branding theme (admin)
        .route(
            "/admin/v1/branding/theme",
            post(set_branding_theme_handler).delete(delete_branding_theme_handler),
        )
        // Branding favicon (public — no auth)
        .route("/branding/favicon", get(branding_favicon_handler))
        // Branding favicon (admin)
        .route(
            "/admin/v1/branding/favicon",
            post(upload_branding_favicon_handler).delete(delete_branding_favicon_handler),
        )
        // Metrics (Prometheus)
        .route("/metrics", get(observability::metrics::metrics_handler))
        // Health
        .route("/health", get(health_check))
        // Static files (SPA fallback)
        .fallback(static_handler)
        .layer(middleware::from_fn(
            observability::middleware::request_id_middleware,
        ))
        .layer(TraceLayer::new_for_http().make_span_with(observability::middleware::make_tracing_span))
        .layer(middleware::from_fn_with_state(state.clone(),browser::guard))
        .layer(middleware::map_response(
            |mut response: axum::response::Response| async move {
                let h=response.headers_mut();
                h.insert("x-content-type-options","nosniff".parse().unwrap());
                h.insert("x-frame-options","DENY".parse().unwrap());
                h.insert("referrer-policy","no-referrer".parse().unwrap());
                h.insert("content-security-policy","default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'".parse().unwrap());
                response.headers_mut().insert(
                    axum::http::header::CACHE_CONTROL,
                    axum::http::HeaderValue::from_static("no-store"),
                );
                response
            },
        ))
        .with_state(state)
}
async fn health_check() -> &'static str {
    "OK"
}

impl axum::extract::FromRef<Arc<AppState>> for crate::state::GatewayState {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self {
            runtime: state.runtime.clone(),
            caches: state.caches.clone(),
            queue_remaining: crate::application::intents::WAIT_BUDGET,
            provider_id: String::new(),
            request_id: uuid::Uuid::new_v4().to_string(),
            settlement_slot: None,
            review_config: state.runtime.review.config.read().unwrap().clone(),
            review_target: None,
            guard_enabled: true,
            observation: None,
            upstream_model: None,
            stores: crate::state::GatewayStores {
                gateway: state.stores.gateway.clone(),
                access: state.stores.access.clone(),
                usage: state.stores.usage.clone(),
                budget: state.stores.budget.clone(),
            },
        }
    }
}

impl axum::extract::FromRef<Arc<AppState>> for crate::state::PortalState {
    fn from_ref(state: &Arc<AppState>) -> Self {
        Self {
            runtime: state.runtime.clone(),
            stores: crate::state::PortalStores {
                credentials: state.stores.credentials.clone(),
                employees: state.stores.employees.clone(),
                reports: state.stores.reports.clone(),
                organization: state.stores.organization.clone(),
                usage: state.stores.usage.clone(),
                budget: state.stores.budget.clone(),
                models: state.stores.models.clone(),
            },
        }
    }
}
