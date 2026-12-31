pub mod handler;
pub mod model;
pub mod portal;
pub mod repository;
pub mod service;

use axum::Router;
use std::sync::Arc;

use crate::state::AppState;

pub fn routes() -> Router<Arc<AppState>> {
    use axum::routing::{get, patch, post};

    Router::new()
        .route("/admin/v1/users", post(handler::create_user_handler))
        .route("/admin/v1/users", get(handler::list_users_handler))
        .route(
            "/admin/v1/users/import/:batch_id/keys",
            post(handler::download_keys),
        )
        // import routes must be registered before :id to avoid conflict
        .route("/admin/v1/users/import", post(handler::import_users_handler))
        .route(
            "/admin/v1/users/import/history",
            get(handler::list_imports_handler),
        )
        .route(
            "/admin/v1/users/import/:batch_id/result",
            get(handler::get_import_result_handler),
        )
        .route("/admin/v1/users/:id", get(handler::get_user_handler))
        .route("/admin/v1/users/:id", patch(handler::update_user_handler))
        .route(
            "/admin/v1/users/:id",
            axum::routing::delete(handler::deactivate_user_handler),
        )
        .route(
            "/admin/v1/users/:id/rotate-key",
            post(handler::rotate_key_handler),
        )
        .route(
            "/admin/v1/users/:id/revoke-key",
            post(handler::revoke_key_handler),
        )
        .route(
            "/admin/v1/users/:id/activate",
            post(handler::activate_user_handler),
        )
}
