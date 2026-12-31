use super::migrate::{self, State};
use crate::{auth, config, tz};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

pub async fn initialize(
    cfg: &config::AppConfig,
    keys: &dyn crate::application::credentials::KeyProtector,
    rewrap: bool,
) -> anyhow::Result<(sqlx::SqlitePool, f64, String)> {
    // Initialize database
    let db = init_database(&cfg.database).await?;

    let engine: String = sqlx::query_scalar("SELECT sqlite_version()")
        .fetch_one(&db)
        .await?;
    tracing::info!(sqlite_version = %engine, "SQLite engine");
    initialize_schema(&db, &cfg.quota).await?;
    super::key_migration::verify(&db, keys, rewrap).await?;

    // Enable WAL mode and set pragmas
    sqlx::query("PRAGMA journal_mode=WAL;").execute(&db).await?;
    sqlx::query("PRAGMA busy_timeout=5000;").execute(&db).await?;
    sqlx::query("PRAGMA foreign_keys=ON;").execute(&db).await?;

    // Initialize admin user if needed
    init_admin_user(&db, &cfg.auth).await?;

    let (initial_rate, initial_display_currency): (f64, String) =
        sqlx::query_as("SELECT usd_to_cny_rate,display_currency FROM quota_configs WHERE id=1")
            .fetch_one(&db)
            .await?;
    Ok((db, initial_rate, initial_display_currency))
}
async fn init_database(db_cfg: &config::DatabaseConfig) -> anyhow::Result<sqlx::SqlitePool> {
    // Ensure parent directory exists
    if let Some(parent) = std::path::Path::new(&db_cfg.path).parent() {
        std::fs::create_dir_all(parent)?;
    }

    let options = SqliteConnectOptions::new()
        .filename(&db_cfg.path)
        .create_if_missing(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(db_cfg.max_read_connections + 1) // +1 for writer
        .connect_with(options)
        .await?;

    Ok(pool)
}

async fn init_admin_user(db: &sqlx::SqlitePool, auth_cfg: &config::AuthConfig) -> anyhow::Result<()> {
    // Check if admin already exists
    if !auth::repository::list_admins(db).await?.is_empty() {
        tracing::info!("Initial admin user already exists, skipping creation");
        return Ok(());
    }

    anyhow::ensure!(
        !auth_cfg.init_admin_password.is_empty(),
        "Initial administrator password required"
    );
    let password_hash = auth::service::hash_password(&auth_cfg.init_admin_password)?;
    let now = tz::now();

    let admin = auth::repository::AdminUser {
        auth_version: 1,
        id: uuid::Uuid::new_v4().to_string(),
        username: auth_cfg.init_admin_username.clone(),
        password_hash,
        display_name: "System Admin".to_string(),
        role: "super_admin".to_string(),
        is_active: 1,
        last_login_at: None,
        created_at: now.clone(),
        updated_at: now,
    };

    auth::repository::insert_admin(db, &admin).await?;
    tracing::info!("Created initial admin user: {}", auth_cfg.init_admin_username);

    Ok(())
}

/// Create the schema in an empty database, or confirm that an existing one is
/// at the version this program needs. Existing databases are never modified.
pub async fn initialize_schema(db: &sqlx::SqlitePool, defaults: &config::QuotaConfig) -> anyhow::Result<()> {
    let mut tx = db.begin().await?;
    match migrate::inspect(&mut tx).await? {
        State::Current => {
            // Permit ordinary lookup-index drift only.
            let drift = migrate::compare(&mut tx, migrate::latest()).await?;
            drift.require_critical()?;
            if !drift.is_intact() {
                tracing::error!(%drift, "Database schema was altered. Run the doctor command");
            }
        }
        state @ State::Behind { .. } => anyhow::bail!(
            "{state} Back up the database, then run `tokreef migrate`. Nothing was changed."
        ),
        State::Empty => {
            migrate::create(&mut tx).await?;
            sqlx::query(
                "UPDATE quota_configs SET default_monthly_microcents=?,reset_day_of_month=? WHERE id=1",
            )
            .bind(defaults.default_monthly_microcents)
            .bind(defaults.reset_day_of_month)
            .execute(&mut *tx)
            .await?;
        }
    }
    let _: i64 = sqlx::query_scalar("SELECT reset_day_of_month FROM quota_configs WHERE id=1")
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
