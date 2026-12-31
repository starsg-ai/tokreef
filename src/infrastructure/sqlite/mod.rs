mod adapters;
pub mod doctor;
pub mod gateway;
pub mod queries;
pub mod startup;
pub use adapters::stores;
pub mod audit;
pub mod provision;

use crate::error::AppError;
impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        AppError::Internal(format!("Database error: {}", e))
    }
}

pub mod auth_repository;
pub mod billing_repository;
pub mod billing_service;
pub mod credentials;
pub mod grant_repository;
pub mod grant_service;
pub mod import_service;
mod intents;
pub mod key_migration;
pub mod migrate;
pub mod model_access_repository;
pub mod model_access_service;
pub mod model_repository;
pub mod org_repository;
pub mod quota_repository;
pub mod quota_service;
mod rows;
pub mod statistics_repository;
pub mod user_repository;
pub mod user_service;
mod review;
