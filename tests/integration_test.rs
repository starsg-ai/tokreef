#![allow(deprecated)]
use sqlx::sqlite::SqlitePoolOptions;

// Re-export crate modules
use tokreef::auth;
use tokreef::billing;
use tokreef::claude;
use tokreef::config;
use tokreef::model;
use tokreef::org;
use tokreef::quota;
use tokreef::statistics;
use tokreef::user;

use tokreef::{
    application::credentials::{Change, Credentials},
    infrastructure::{keyfile::FileKeys, sqlite::credentials::KeyDb},
};
fn keys()->std::sync::Arc<FileKeys>{
 static KEY:std::sync::OnceLock<std::sync::Arc<FileKeys>>=std::sync::OnceLock::new();
 KEY.get_or_init(||{
 let tmp=tempfile::tempdir().unwrap();
 FileKeys::generate(&tmp.path().join("keys"),1).unwrap();
 std::sync::Arc::new(FileKeys::load(&tmp.path().join("keys"),1).unwrap())
 }).clone()
}
fn secured(pool:&sqlx::SqlitePool)->KeyDb{KeyDb{pool:pool.clone(),provider:keys()}}
async fn exchange(pool:&sqlx::SqlitePool,info:auth::sso::SsoUserInfo,domain:&str)->Result<(user::model::UserResponse,String),tokreef::error::AppError>{
 let db=secured(pool);
 let user=auth::sso::provision_user(&db,info,domain).await?;
 let key=db.reveal(&user.id,user.auth_version,"sso_exchange").await?;
 Ok((user,key))
}

async fn setup_db() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("Failed to create in-memory SQLite pool");

    tokreef::infrastructure::sqlite::startup::initialize_schema(
        &pool,
        &config::QuotaConfig::default(),
    )
    .await
    .unwrap();

    pool
}

/// Helper: insert an admin user into the DB so that FK constraints on batch_imports are satisfied.
async fn insert_test_admin(pool: &sqlx::SqlitePool, admin_id: &str) {
    let hash = auth::service::hash_password("password").unwrap();
    let admin = auth::repository::AdminUser {
        auth_version:1,
        id: admin_id.to_string(),
        username: format!("admin-{}", admin_id),
        password_hash: hash,
        display_name: "Test Admin".to_string(),
        role: "super_admin".to_string(),
        is_active: 1,
        last_login_at: None,
        created_at: "2026-01-01T00:00:00".to_string(),
        updated_at: "2026-01-01T00:00:00".to_string(),
    };
    auth::repository::insert_admin(pool, &admin)
        .await
        .unwrap();
}

// ─────────────────────────────────────────────
// Auth service tests
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_password_hash_and_verify() {
    let hash = auth::service::hash_password("mypassword").unwrap();
    assert!(auth::service::verify_password("mypassword", &hash).unwrap());
    assert!(!auth::service::verify_password("wrongpassword", &hash).unwrap());
}

#[tokio::test]
async fn test_jwt_create_and_verify() {
    let secret = "test-secret";
    let token =
        auth::service::create_jwt(1,"admin-1", "admin", "super_admin", secret, 24).unwrap();
    let claims = auth::service::verify_jwt(&token, secret).unwrap();
    assert_eq!(claims.sub, "admin-1");
    assert_eq!(claims.username, "admin");
    assert_eq!(claims.role, "super_admin");
}

#[tokio::test]
async fn test_jwt_verify_wrong_secret() {
    let token =
        auth::service::create_jwt(1,"admin-1", "admin", "super_admin", "secret1", 24).unwrap();
    let result = auth::service::verify_jwt(&token, "secret2");
    assert!(result.is_err());
}

#[tokio::test]
async fn test_sk_generation() {
    let (plaintext, hash, prefix) = auth::service::generate_sk();
    assert!(plaintext.starts_with("sk-tr-"));
    assert_eq!(plaintext.len(), 70); // "sk-tr-" + 64 hex chars
    assert!(!hash.is_empty());
    assert!(plaintext[6..].bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(prefix, &plaintext[..12]);

    // Hash should be deterministic
    let hash2 = auth::service::hash_sk(&plaintext);
    assert_eq!(hash, hash2);
}

// ─────────────────────────────────────────────
// Billing calculation tests
// ─────────────────────────────────────────────

#[test]
fn test_cost_calculation_zero() {
    let cost = billing::service::calculate_cost(0, 0, 300, 600);
    assert_eq!(cost, 0);
}

#[test]
fn test_cost_calculation_basic() {
    // 1000 input tokens at 300 cents/million = ceil(300000/1000000) = 1
    let cost = billing::service::calculate_cost(1000, 0, 300, 0);
    assert_eq!(cost, 1);
}

#[test]
fn test_cost_calculation_both_directions() {
    // 1M input at 300 + 500K output at 600 = 300 + 300 = 600
    let cost = billing::service::calculate_cost(1_000_000, 500_000, 300, 600);
    assert_eq!(cost, 600);
}

#[test]
fn test_cost_calculation_ceiling() {
    // 1 token at 300/million = ceil(300/1000000) = 1 (ceiling)
    let cost = billing::service::calculate_cost(1, 0, 300, 0);
    assert_eq!(cost, 1);
}

// ─────────────────────────────────────────────
// Admin user repository tests
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_admin_crud() {
    let pool = setup_db().await;

    // Create admin
    let hash = auth::service::hash_password("password").unwrap();
    let admin = auth::repository::AdminUser {
        auth_version:1,
        id: "admin-1".to_string(),
        username: "testadmin".to_string(),
        password_hash: hash,
        display_name: "Test Admin".to_string(),
        role: "super_admin".to_string(),
        is_active: 1,
        last_login_at: None,
        created_at: "2026-01-01T00:00:00".to_string(),
        updated_at: "2026-01-01T00:00:00".to_string(),
    };

    auth::repository::insert_admin(&pool, &admin)
        .await
        .unwrap();

    // Find by username
    let found = auth::repository::find_admin_by_username(&pool, "testadmin")
        .await
        .unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap().display_name, "Test Admin");

    // Find by id
    let found = auth::repository::find_admin_by_id(&pool, "admin-1")
        .await
        .unwrap();
    assert!(found.is_some());

    // Not found
    let not_found = auth::repository::find_admin_by_username(&pool, "nonexistent")
        .await
        .unwrap();
    assert!(not_found.is_none());

    // Update login time
    auth::repository::update_admin_login_time(&pool, "admin-1")
        .await
        .unwrap();
    let updated = auth::repository::find_admin_by_id(&pool, "admin-1")
        .await
        .unwrap()
        .unwrap();
    assert!(updated.last_login_at.is_some());

    // List admins
    let admins = auth::repository::list_admins(&pool).await.unwrap();
    assert_eq!(admins.len(), 1);
}

// ─────────────────────────────────────────────
// SK repository tests
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_sk_operations() {
    let pool = setup_db().await;

    // Create a user first (needed for FK)
    sqlx::query(
        "INSERT INTO users (id, employee_id, email, name, is_active, created_at, updated_at) \
         VALUES ('u1', 'E001', 'test@test.com', 'Test', 1, datetime('now'), datetime('now'))",
    )
    .execute(&pool)
    .await
    .unwrap();

    insert_test_admin(&pool,"owner").await;
    let db=secured(&pool);
    let key=db.change("owner","u1",1,Change::Rotate).await.unwrap().secret_key.unwrap();
    let hash=auth::service::hash_sk(&key);
    // Find by hash
    let found = auth::repository::find_active_sk_by_hash(&pool, &hash)
        .await
        .unwrap();
    assert!(found.is_some());
    let (user_id, is_active) = found.unwrap();
    assert_eq!(user_id, "u1");
    assert!(is_active);

    // Revoke
    db.change("owner","u1",2,Change::Revoke).await.unwrap();
    let found = auth::repository::find_active_sk_by_hash(&pool, &hash)
        .await
        .unwrap();
    assert!(found.is_none());
}

// ─────────────────────────────────────────────
// User service tests
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_create_user() {
    let pool = setup_db().await;

    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user1@example.com".to_string(),
        name: "Test User".to_string(),
        business_unit: Some("Engineering".to_string()),
        department: Some("Platform".to_string()),
        team: Some("Backend".to_string()),
    };

    let resp = user::service::create_user(&secured(&pool), req,None).await.unwrap();
    assert_eq!(resp.employee_id, "E001");
    assert_eq!(resp.name, "Test User");
    assert!(resp.secret_key.is_some());
    assert!(resp.sk_prefix.is_some());
    assert!(resp.is_active);
}

#[tokio::test]
async fn test_create_duplicate_user() {
    let pool = setup_db().await;

    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user1@example.com".to_string(),
        name: "User 1".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    user::service::create_user(&secured(&pool), req,None).await.unwrap();

    // Duplicate employee_id
    let req2 = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user2@example.com".to_string(),
        name: "User 2".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    let result = user::service::create_user(&secured(&pool), req2,None).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn test_user_list_and_search() {
    let pool = setup_db().await;

    // Create three users
    for i in 1..=3 {
        let req = user::model::CreateUserRequest {
            employee_id: format!("E00{}", i),
            email: format!("user{}@example.com", i),
            name: format!("User {}", i),
            business_unit: Some("Engineering".to_string()),
            department: if i <= 2 {
                Some("Platform".to_string())
            } else {
                Some("Data".to_string())
            },
            team: None,
        };
        user::service::create_user(&secured(&pool), req,None).await.unwrap();
    }

    // List all
    let query = user::model::UserListQuery {
        search: None,
        business_unit: None,
        department: None,
        team: None,
        org_node_id: None,
        is_active: None,
        page: 1,
        page_size: 20,
    };
    let resp = user::service::list_users(&pool, query).await.unwrap();
    assert_eq!(resp.total, 3);
    assert_eq!(resp.users.len(), 3);

    // Search
    let query = user::model::UserListQuery {
        search: Some("User 1".to_string()),
        business_unit: None,
        department: None,
        team: None,
        org_node_id: None,
        is_active: None,
        page: 1,
        page_size: 20,
    };
    let resp = user::service::list_users(&pool, query).await.unwrap();
    assert_eq!(resp.total, 1);

    // Filter by department
    let query = user::model::UserListQuery {
        search: None,
        business_unit: None,
        department: Some("Platform".to_string()),
        team: None,
        org_node_id: None,
        is_active: None,
        page: 1,
        page_size: 20,
    };
    let resp = user::service::list_users(&pool, query).await.unwrap();
    assert_eq!(resp.total, 2);
}

// ─────────────────────────────────────────────
// Manager portal member search
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_list_manager_members_search() {
    let pool = setup_db().await;

    // Under /root/team/, mgr manages alice and bob.
    sqlx::query(
        "INSERT INTO org_node (id, code, parent_id, name, path, depth, created_at, updated_at) VALUES \
         ('n-root','ROOT',NULL,'Root','/root/',0,'2026-01-01T00:00:00','2026-01-01T00:00:00'), \
         ('n-team','TEAM','n-root','Team','/root/team/',1,'2026-01-01T00:00:00','2026-01-01T00:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();

    for (id, eid, name, email) in [
        ("u-mgr", "E000", "Manager", "mgr@test.com"),
        ("u-alice", "E001", "Alice", "alice@test.com"),
        ("u-bob", "E002", "Bob", "bob@test.com"),
    ] {
        sqlx::query(
            "INSERT INTO users (id, employee_id, email, name, is_active, created_at, updated_at) \
             VALUES (?, ?, ?, ?, 1, datetime('now'), datetime('now'))",
        )
        .bind(id)
        .bind(eid)
        .bind(email)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }

    sqlx::query(
        "INSERT INTO org_membership (id, user_id, org_node_id, created_at) VALUES \
         ('m-alice','u-alice','n-team','2026-01-01T00:00:00'), \
         ('m-bob','u-bob','n-team','2026-01-01T00:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO org_node_manager (id, org_node_id, user_id, created_at) \
         VALUES ('mgr-team','n-team','u-mgr','2026-01-01T00:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Both managed members appear without a filter.
    let all = org::repository::list_manager_members(&pool, "u-mgr", None)
        .await
        .unwrap();
    assert_eq!(all.len(), 2);

    // Filter by name.
    let by_name = org::repository::list_manager_members(&pool, "u-mgr", Some("Alice"))
        .await
        .unwrap();
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].name, "Alice");

    // Filter by employee ID.
    let by_eid = org::repository::list_manager_members(&pool, "u-mgr", Some("E002"))
        .await
        .unwrap();
    assert_eq!(by_eid.len(), 1);
    assert_eq!(by_eid[0].employee_id, "E002");

    // Filter by email.
    let by_email = org::repository::list_manager_members(&pool, "u-mgr", Some("bob@test.com"))
        .await
        .unwrap();
    assert_eq!(by_email.len(), 1);

    // No match yields an empty result.
    let none = org::repository::list_manager_members(&pool, "u-mgr", Some("zzz"))
        .await
        .unwrap();
    assert_eq!(none.len(), 0);
}

#[tokio::test]
async fn test_deactivate_user() {
    let pool = setup_db().await;
    insert_test_admin(&pool,"owner").await;

    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user1@example.com".to_string(),
        name: "User 1".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    let resp = user::service::create_user(&secured(&pool), req,None).await.unwrap();
    let user_id = resp.id.clone();

    // Deactivate
    secured(&pool).change("owner",&user_id,1,Change::Disable)
        .await
        .unwrap();

    // Verify deactivated
    let detail = user::service::get_user_detail(&pool, &user_id)
        .await
        .unwrap();
    assert!(!detail.is_active);
}

#[tokio::test]
async fn test_rotate_key() {
    let pool = setup_db().await;
    insert_test_admin(&pool,"owner").await;

    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user1@example.com".to_string(),
        name: "User 1".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    let resp = user::service::create_user(&secured(&pool), req,None).await.unwrap();
    let user_id = resp.id.clone();
    let old_sk = resp.secret_key.clone().unwrap();

    // Rotate
    let new_resp = secured(&pool).change("owner",&user_id,1,Change::Rotate).await.unwrap();
    let new_sk = new_resp.secret_key.unwrap();
    assert_ne!(old_sk, new_sk);

    // Old SK should no longer work
    let old_hash = auth::service::hash_sk(&old_sk);
    let found = auth::repository::find_active_sk_by_hash(&pool, &old_hash)
        .await
        .unwrap();
    if let Some((_, is_active)) = found {
        assert!(!is_active);
    }
}

// ─────────────────────────────────────────────
// CSV Import tests
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_csv_import() {
    let pool = setup_db().await;

    // batch_imports has FK on admin_user_id -> admin_users(id)
    insert_test_admin(&pool, "admin-1").await;

    let csv_data = b"employee_id,name,email,business_unit,department,team\nE001,User One,one@test.com,Eng,Platform,Backend\nE002,User Two,two@test.com,Eng,Data,\n";

    let (result, csv_content) =
        user::service::import_users_from_csv(&secured(&pool), "admin-1", "test.csv", csv_data)
            .await
            .unwrap();

    assert_eq!(result.total, 2);
    assert_eq!(result.success, 2);
    assert_eq!(result.failed, 0);
    assert_eq!(result.skipped, 0);
    assert!(!csv_content.contains("sk-tr-"));
    assert!(secured(&pool).download("admin-1",&result.batch_id).await.unwrap().contains("sk-tr-"));
}

#[tokio::test]
async fn test_csv_import_skip_duplicates() {
    let pool = setup_db().await;

    // batch_imports has FK on admin_user_id -> admin_users(id)
    insert_test_admin(&pool, "admin-1").await;

    // Create a user first
    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "existing@test.com".to_string(),
        name: "Existing".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    user::service::create_user(&secured(&pool), req,None).await.unwrap();

    // Import CSV with existing employee_id
    let csv_data =
        b"employee_id,name,email\nE001,Dup User,dup@test.com\nE002,New User,new@test.com\n";

    let (result, _) =
        user::service::import_users_from_csv(&secured(&pool), "admin-1", "test.csv", csv_data)
            .await
            .unwrap();

    assert_eq!(result.total, 2);
    assert_eq!(result.success, 1);
    assert_eq!(result.skipped, 1);
}

// ─────────────────────────────────────────────
// Model repository tests
// ─────────────────────────────────────────────

async fn add_model(pool: &sqlx::SqlitePool, name: &str, display: &str, input: i64, output: i64) -> model::ModelConfig {
    model::repository::create_model(
        pool, name, Some(display), None, input, output, "USD",
        Default::default(), Default::default(), Default::default(),
    ).await.unwrap()
}

#[tokio::test]
async fn test_model_create_and_list() {
    let pool = setup_db().await;
    add_model(&pool, "gpt-4o", "GPT-4o", 300, 600).await;
    add_model(&pool, "gpt-3.5-turbo", "GPT-3.5 Turbo", 50, 150).await;

    let models = model::repository::list_models(&pool).await.unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].model_name, "gpt-3.5-turbo"); // sorted alphabetically
    assert_eq!(models[1].model_name, "gpt-4o");
    assert_eq!(models[1].input_price_per_million_tokens_cents, 300);
    assert_eq!(models[1].output_price_per_million_tokens_cents, 600);
}

#[tokio::test]
async fn test_model_update_pricing() {
    let pool = setup_db().await;
    let model = add_model(&pool, "gpt-4o", "GPT-4o", 300, 600).await;

    let patch = serde_json::from_value(serde_json::json!({
        "input_price_per_million_tokens_cents": 500,
        "output_price_per_million_tokens_cents": 1000
    })).unwrap();
    model::repository::update_model(&pool, &model.id, &patch).await.unwrap();

    let m = model::repository::find_model_by_name(&pool, "gpt-4o")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m.input_price_per_million_tokens_cents, 500);
    assert_eq!(m.output_price_per_million_tokens_cents, 1000);
    // Should still be only one model
    assert_eq!(model::repository::list_models(&pool).await.unwrap().len(), 1);
}

#[tokio::test]
async fn test_model_enable_disable() {
    let pool = setup_db().await;

    add_model(&pool, "gpt-4o", "GPT-4o", 300, 600).await;

    let m = model::repository::find_model_by_name(&pool, "gpt-4o")
        .await
        .unwrap()
        .unwrap();
    assert!(!m.is_enabled);

    model::repository::enable_model(&pool, &m.id).await.unwrap();
    let m = model::repository::find_model_by_id(&pool, &m.id)
        .await
        .unwrap()
        .unwrap();
    assert!(m.is_enabled);

    model::repository::disable_model(&pool, &m.id).await.unwrap();
    let m = model::repository::find_model_by_id(&pool, &m.id)
        .await
        .unwrap()
        .unwrap();
    assert!(!m.is_enabled);

    model::repository::enable_model(&pool, &m.id).await.unwrap();
    let m = model::repository::find_model_by_id(&pool, &m.id)
        .await
        .unwrap()
        .unwrap();
    assert!(m.is_enabled);
}

#[tokio::test]
async fn test_model_update_display_name() {
    let pool = setup_db().await;

    add_model(&pool, "gpt-4o", "GPT-4o", 300, 600).await;

    let m = model::repository::find_model_by_name(&pool, "gpt-4o")
        .await
        .unwrap()
        .unwrap();

    let patch = serde_json::from_value(serde_json::json!({
        "display_name": "GPT-4o (Updated)", "upstream_model_id": "gpt-4o-2024"
    })).unwrap();
    model::repository::update_model(&pool, &m.id, &patch).await.unwrap();

    let m = model::repository::find_model_by_id(&pool, &m.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(m.display_name.unwrap(), "GPT-4o (Updated)");
    assert_eq!(m.upstream_model_id.unwrap(), "gpt-4o-2024");
}

#[tokio::test]
async fn test_model_enable_nonexistent() {
    let pool = setup_db().await;
    let result = model::repository::enable_model(&pool, "nonexistent-id").await;
    assert!(result.is_err());
}

// ─────────────────────────────────────────────
// Quota repository tests
// ─────────────────────────────────────────────

async fn seed_budget(pool: &sqlx::SqlitePool, who: &str, amount: i64, used: i64) {
    tokreef::grant::service::configure_base_quota(pool, None, "user", who, amount, 100, "direct")
        .await
        .unwrap();
    tokreef::grant::service::deduct_from_user(pool, who, used)
        .await
        .unwrap();
}

#[tokio::test]
async fn direct_grant_is_not_an_implicit_default() {
    let db = setup_db().await;
    insert_test_user(&db, "u1", "E001", "one@example.com").await;
    let summary = quota::service::summary(&db, "u1").await.unwrap();
    assert_eq!(summary.remaining_microcents, 0);
    seed_budget(&db, "u1", 100, 80).await;
    seed_budget(&db, "u1", 150, 0).await;
    assert_eq!(
        quota::service::summary(&db, "u1")
            .await
            .unwrap()
            .remaining_microcents,
        70
    );
}
#[tokio::test]
async fn test_global_quota_config() {
    let pool = setup_db().await;

    let config = quota::repository::get_global_config(&pool).await.unwrap();
    // micro-cents: seeded 50000 cents × 1e6
    assert_eq!(config.default_monthly_microcents, 50_000 * 1_000_000);
    assert_eq!(config.reset_day_of_month, 1);

    quota::repository::update_global_config(&pool, 100_000, 15, 7.0, "USD")
        .await
        .unwrap();

    let config = quota::repository::get_global_config(&pool).await.unwrap();
    assert_eq!(config.default_monthly_microcents, 100_000);
    assert_eq!(config.reset_day_of_month, 15);
}

#[tokio::test]
async fn test_usage_record_insert_and_list() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u1", "E001", "user1@test.com").await;

    billing::repository::insert_usage_record(
        &pool, "rec-1", "u1", "gpt-4o", "req-1",
        1000, 500, 2, Some(1200), Some(200), None, 0,
    )
    .await
    .unwrap();

    billing::repository::insert_usage_record(
        &pool, "rec-2", "u1", "gpt-3.5-turbo", "req-2",
        2000, 1000, 2, Some(800), Some(200), None, 0,
    )
    .await
    .unwrap();

    let query = billing::model::UsageQuery {
        settlement_status: None,
        user_id: None,
        search: None,
        model_name: None,
        start: None,
        end: None,
        page: Some(1),
        page_size: Some(10),
    };
    let (records, total) = billing::repository::list_usage_records(&pool, &query)
        .await
        .unwrap();
    assert_eq!(total, 2);
    assert_eq!(records.len(), 2);
}

#[tokio::test]
async fn test_usage_record_filter_by_model() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u1", "E001", "user1@test.com").await;

    billing::repository::insert_usage_record(
        &pool, "rec-1", "u1", "gpt-4o", "req-1",
        1000, 500, 2, None, Some(200), None, 0,
    )
    .await
    .unwrap();

    billing::repository::insert_usage_record(
        &pool, "rec-2", "u1", "gpt-3.5-turbo", "req-2",
        2000, 1000, 2, None, Some(200), None, 0,
    )
    .await
    .unwrap();

    let query = billing::model::UsageQuery {
        settlement_status: None,
        user_id: None,
        search: None,
        model_name: Some("gpt-4o".to_string()),
        start: None,
        end: None,
        page: Some(1),
        page_size: Some(10),
    };
    let (records, total) = billing::repository::list_usage_records(&pool, &query)
        .await
        .unwrap();
    assert_eq!(total, 1);
    assert_eq!(records[0].model_name, "gpt-4o");
}

#[tokio::test]
async fn test_usage_summary() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u1", "E001", "user1@test.com").await;

    billing::repository::insert_usage_record(
        &pool, "rec-1", "u1", "gpt-4o", "req-1",
        1000, 500, 9, None, Some(200), None, 0,
    )
    .await
    .unwrap();

    billing::repository::insert_usage_record(
        &pool, "rec-2", "u1", "gpt-4o", "req-2",
        2000, 1000, 18, None, Some(200), None, 0,
    )
    .await
    .unwrap();

    let summary = billing::repository::get_usage_summary(&pool, Some("u1"), None, None)
        .await
        .unwrap();
    assert_eq!(summary.total_requests, 2);
    assert_eq!(summary.total_input_tokens, 3000);
    assert_eq!(summary.total_output_tokens, 1500);
    assert_eq!(summary.total_cost_cents, 27);
}

#[tokio::test]
async fn test_usage_pagination() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u1", "E001", "user1@test.com").await;

    for i in 0..25 {
        billing::repository::insert_usage_record(
            &pool,
            &format!("rec-{}", i),
            "u1",
            "gpt-4o",
            &format!("req-{}", i),
            100, 50, 2, None, Some(200), None, 0,
        )
        .await
        .unwrap();
    }

    let query = billing::model::UsageQuery {
        settlement_status: None,
        user_id: None,
        search: None,
        model_name: None,
        start: None,
        end: None,
        page: Some(1),
        page_size: Some(10),
    };
    let (records, total) = billing::repository::list_usage_records(&pool, &query)
        .await
        .unwrap();
    assert_eq!(total, 25);
    assert_eq!(records.len(), 10);

    let query_page2 = billing::model::UsageQuery {
        settlement_status: None,
        user_id: None,
        search: None,
        model_name: None,
        start: None,
        end: None,
        page: Some(3),
        page_size: Some(10),
    };
    let (records, _) = billing::repository::list_usage_records(&pool, &query_page2)
        .await
        .unwrap();
    assert_eq!(records.len(), 5);
}

// ─────────────────────────────────────────────
// Statistics repository tests
// ─────────────────────────────────────────────

/// Helper to seed usage data for statistics tests
async fn seed_usage_data(pool: &sqlx::SqlitePool) {
    // Create users
    insert_test_user(&pool, "u1", "E001", "alice@test.com").await;
    insert_test_user_with_org(&pool, "u2", "E002", "bob@test.com", "Engineering", "Platform").await;

    // Create models
    add_model(&pool, "gpt-4o", "GPT-4o", 300, 600).await;
    add_model(&pool, "gpt-3.5-turbo", "GPT-3.5", 50, 150).await;

    // Insert usage records with specific timestamps
    for i in 0..5 {
        billing::repository::insert_usage_record(
            &pool,
            &format!("sr-1-{}", i),
            "u1",
            "gpt-4o",
            &format!("req-1-{}", i),
            1000, 500, 9,
            Some(1200 + i * 100),
            Some(200),
            None, 0,
        )
        .await
        .unwrap();
    }

    for i in 0..3 {
        billing::repository::insert_usage_record(
            &pool,
            &format!("sr-2-{}", i),
            "u2",
            "gpt-3.5-turbo",
            &format!("req-2-{}", i),
            2000, 1000, 3,
            Some(800 + i * 50),
            Some(200),
            None, 0,
        )
        .await
        .unwrap();
    }
}

async fn insert_test_user(pool: &sqlx::SqlitePool, id: &str, eid: &str, email: &str) {
    sqlx::query(
        "INSERT INTO users (id, employee_id, email, name, is_active, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 1, datetime('now'), datetime('now'))",
    )
    .bind(id)
    .bind(eid)
    .bind(email)
    .bind(format!("User {}", eid))
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_test_user_with_org(
    pool: &sqlx::SqlitePool,
    id: &str,
    eid: &str,
    email: &str,
    bu: &str,
    dept: &str,
) {
    sqlx::query(
        "INSERT INTO users (id, employee_id, email, name, business_unit, department, is_active, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, 1, datetime('now'), datetime('now'))",
    )
    .bind(id)
    .bind(eid)
    .bind(email)
    .bind(format!("User {}", eid))
    .bind(bu)
    .bind(dept)
    .execute(pool)
    .await
    .unwrap();
}

/// Group by direct membership only, without rolling up descendants.
/// Count each membership once and include memberships in user rankings.
#[tokio::test]
async fn test_org_node_stats_and_ranking_carry_org_nodes() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await; // u1 spends 5 x 9 = 45 and u2 spends 3 x 3 = 9.

    let root = org::repository::create_node(&pool, "R", "研发中心", None)
        .await
        .unwrap();
    let team = org::repository::create_node(&pool, "T", "网关组", Some(&root.id))
        .await
        .unwrap();
    // u1 belongs to root and team, u2 only to team.
    org::repository::add_membership(&pool, "u1", &root.id).await.unwrap();
    org::repository::add_membership(&pool, "u1", &team.id).await.unwrap();
    org::repository::add_membership(&pool, "u2", &team.id).await.unwrap();

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let groups = statistics::repository::query_org_node_stats(&pool, start, end, "USD", 7.0)
        .await
        .unwrap();
    let by_code = |c: &str| {
        groups
            .iter()
            .find(|g| g.org_node_code.as_deref() == Some(c))
            .unwrap_or_else(|| panic!("节点 {} 没出现在分组结果里", c))
    };

    // The team includes both users.
    assert_eq!(by_code("T").total_cost_cents, 54);
    assert_eq!(by_code("T").active_users, 2);
    assert_eq!(by_code("T").org_node_name.as_deref(), Some("网关组"));
    // Only u1 belongs directly to the parent.
    assert_eq!(by_code("R").total_cost_cents, 45);
    assert_eq!(by_code("R").active_users, 1);
    // Leave historical fields unset for org_node.
    assert!(by_code("T").department.is_none() && by_code("T").business_unit.is_none());

    // Rankings list memberships in ancestor-first path order.
    let (rows, _) =
        statistics::repository::query_user_ranking(&pool, start, end, "cost", None, None, None, 1, 20, "USD", 7.0)
            .await
            .unwrap();
    let u1 = rows.iter().find(|r| r.user_id == "u1").unwrap();
    assert_eq!(
        u1.org_nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(),
        vec!["研发中心", "网关组"]
    );

    // Root filters include all descendants. Empty nodes match no users.
    let (rows, total) = statistics::repository::query_user_ranking(
        &pool, start, end, "cost", None, None, Some(&root.id), 1, 20, "USD", 7.0,
    )
    .await
    .unwrap();
    assert_eq!(total, 2);
    assert_eq!(rows.len(), 2);

    let empty = org::repository::create_node(&pool, "S", "空组", Some(&root.id))
        .await
        .unwrap();
    let (rows, total) = statistics::repository::query_user_ranking(
        &pool, start, end, "cost", None, None, Some(&empty.id), 1, 20, "USD", 7.0,
    )
    .await
    .unwrap();
    assert_eq!(total, 0);
    assert!(rows.is_empty());
}

#[tokio::test]
async fn test_user_ranking_sums_grants() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;
    seed_budget(&pool, "u1", 100000000, 40000000).await;
    seed_budget(&pool, "u2", 200000000, 50000000).await;
    let (rows, _) = statistics::repository::query_user_ranking(
        &pool,
        "2000-01-01T00:00:00",
        "2099-12-31T23:59:59",
        "cost",
        None,
        None,
        None,
        1,
        20,
        "USD",
        7.0,
    )
    .await
    .unwrap();

    let u1 = rows.iter().find(|r| r.user_id == "u1").unwrap();
    assert_eq!(u1.quota_amount_microcents, Some(100_000_000));
    assert_eq!(u1.quota_used_microcents, Some(40_000_000));
    assert_eq!(u1.quota_usage_percentage, Some(40.0));

    let u2 = rows.iter().find(|r| r.user_id == "u2").unwrap();
    assert_eq!(u2.quota_amount_microcents, Some(200_000_000));
    assert_eq!(u2.quota_used_microcents, Some(50_000_000));
    assert_eq!(u2.quota_usage_percentage, Some(25.0));
}

#[tokio::test]
async fn test_statistics_overview() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let overview = statistics::repository::query_overview(&pool, start, end, "USD", 7.0)
        .await
        .unwrap();
    assert_eq!(overview.total_requests, 8); // 5 + 3
    assert_eq!(overview.active_users, 2);
    assert_eq!(overview.active_models, 2);
    assert_eq!(overview.total_cost_cents, 5 * 9 + 3 * 3); // 45 + 9 = 54
    assert_eq!(overview.total_input_tokens, 5 * 1000 + 3 * 2000); // 5000 + 6000 = 11000
    assert_eq!(overview.total_output_tokens, 5 * 500 + 3 * 1000); // 2500 + 3000 = 5500
}

#[tokio::test]
async fn test_statistics_model_ranking() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let ranking = statistics::repository::query_model_ranking(&pool, start, end, "cost")
        .await
        .unwrap();
    assert_eq!(ranking.len(), 2);
    // gpt-4o has higher cost (45 vs 9), should be first
    assert_eq!(ranking[0].model_name, "gpt-4o");
    assert_eq!(ranking[0].total_requests, 5);
    assert_eq!(ranking[0].total_cost_cents, 45);
    assert_eq!(ranking[1].model_name, "gpt-3.5-turbo");
    assert_eq!(ranking[1].total_cost_cents, 9);
    // Percentages should add up roughly to 100
    let pct_sum = ranking[0].cost_percentage + ranking[1].cost_percentage;
    assert!((pct_sum - 100.0).abs() < 0.01);
}

#[tokio::test]
async fn test_statistics_model_detail() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let detail = statistics::repository::query_model_detail(&pool, "gpt-4o", start, end)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(detail.model_name, "gpt-4o");
    assert_eq!(detail.total_requests, 5);
    assert_eq!(detail.input_price, 300);
    assert_eq!(detail.output_price, 600);
}

#[tokio::test]
async fn test_statistics_model_top_users() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let top = statistics::repository::query_model_top_users(&pool, "gpt-4o", start, end, 10)
        .await
        .unwrap();
    assert_eq!(top.len(), 1); // only u1 uses gpt-4o
    assert_eq!(top[0].user_id, "u1");
    assert_eq!(top[0].cost_cents, 45);
}

#[tokio::test]
async fn test_statistics_user_detail_summary() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let summary = statistics::repository::query_user_detail_summary(&pool, "u1", start, end, "USD", 7.0)
        .await
        .unwrap();
    assert_eq!(summary.total_requests, 5);
    assert_eq!(summary.total_cost_cents, 45);
}

#[tokio::test]
async fn test_statistics_user_model_breakdown() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    // u1 only uses gpt-4o
    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let breakdown = statistics::repository::query_user_model_breakdown(&pool, "u1", start, end, "USD", 7.0)
        .await
        .unwrap();
    assert_eq!(breakdown.len(), 1);
    assert_eq!(breakdown[0].model_name, "gpt-4o");
    assert_eq!(breakdown[0].requests, 5);
    assert!((breakdown[0].percentage - 100.0).abs() < 0.01);
}

#[tokio::test]
async fn test_statistics_trends() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let trends = statistics::repository::query_trends(&pool, start, end, "day", None, None, "USD", 7.0)
        .await
        .unwrap();
    // All records have datetime('now'), so should be grouped into one day
    assert_eq!(trends.len(), 1);
    assert_eq!(trends[0].requests, 8);
}

#[tokio::test]
async fn test_statistics_trends_with_model_filter() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await;

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    let trends = statistics::repository::query_trends(&pool, start, end, "day", Some("gpt-4o"), None, "USD", 7.0)
        .await
        .unwrap();
    assert_eq!(trends.len(), 1);
    assert_eq!(trends[0].requests, 5);
}

#[tokio::test]
async fn test_statistics_quota_alerts() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u1", "E001", "user1@test.com").await;

    seed_budget(&pool, "u1", 50000 * 1000000, 40000 * 1000000).await;
    // Threshold 70% should include this user
    let alerts = statistics::repository::query_quota_alerts(&pool, 70.0)
        .await
        .unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].user_id, "u1");
    assert!(alerts[0].usage_pct >= 70.0);

    // Threshold 90% should exclude this user
    let alerts = statistics::repository::query_quota_alerts(&pool, 90.0)
        .await
        .unwrap();
    assert_eq!(alerts.len(), 0);
}

#[tokio::test]
async fn test_statistics_overview_empty() {
    let pool = setup_db().await;

    let overview = statistics::repository::query_overview(
        &pool,
        "2000-01-01T00:00:00",
        "2099-12-31T23:59:59",
        "USD",
        7.0,
    )
    .await
    .unwrap();
    assert_eq!(overview.total_requests, 0);
    assert_eq!(overview.active_users, 0);
    assert_eq!(overview.total_cost_cents, 0);
}

#[tokio::test]
async fn test_statistics_overview_converts_cny_to_usd_with_ceiling() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u-cny", "E-CNY", "cny@test.com").await;
    insert_test_user(&pool, "u-usd", "E-USD", "usd@test.com").await;

    // 700 CNY fen / 7.0 = 100 USD cents exactly
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at, currency) \
         VALUES ('rec-cny-1', 'u-cny', 'glm-5', 'req-cny-1', 100, 100, 700, \
         '2026-01-01T00:00:00', 200, '2026-01-01T00:00:00', 'CNY')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // 100 CNY fen / 7.0 rounds up to 15 USD cents
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at, currency) \
         VALUES ('rec-cny-2', 'u-cny', 'glm-5', 'req-cny-2', 50, 50, 100, \
         '2026-01-02T00:00:00', 200, '2026-01-02T00:00:00', 'CNY')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // 200 USD ¢ — passes through unchanged
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at, currency) \
         VALUES ('rec-usd-1', 'u-usd', 'gpt-4o', 'req-usd-1', 200, 200, 200, \
         '2026-01-03T00:00:00', 200, '2026-01-03T00:00:00', 'USD')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Historical row with NULL currency — must be treated as USD (no conversion)
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at) \
         VALUES ('rec-null-1', 'u-usd', 'gpt-4o', 'req-null-1', 100, 100, 50, \
         '2026-01-04T00:00:00', 200, '2026-01-04T00:00:00')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let overview = statistics::repository::query_overview(
        &pool,
        "2000-01-01T00:00:00",
        "2099-12-31T23:59:59",
        "USD",
        7.0,
    )
    .await
    .unwrap();

    // Expected: 100 (CNY 700→100) + 15 (CNY 100→15) + 200 (USD) + 50 (NULL→USD) = 365
    assert_eq!(overview.total_cost_cents, 365);
    assert_eq!(overview.total_requests, 4);
    assert_eq!(overview.active_users, 2);
}

#[tokio::test]
async fn converted_cost_is_debited_once() {
    let db = setup_db().await;
    insert_test_user(&db, "u1", "E001", "one@example.com").await;
    seed_budget(&db, "u1", 1000, 0).await;
    for (v, c) in [(700, "CNY"), (100, "CNY"), (200, "USD"), (50, "")] {
        tokreef::grant::service::deduct_from_user(
            &db,
            "u1",
            billing::service::convert_to_usd_cents(v, c, 7.),
        )
        .await
        .unwrap();
    }
    assert_eq!(
        quota::service::summary(&db, "u1").await.unwrap().used_microcents,
        365
    );
}

#[tokio::test]
async fn test_update_user() {
    let pool = setup_db().await;

    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user1@example.com".to_string(),
        name: "User 1".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    let resp = user::service::create_user(&secured(&pool), req,None).await.unwrap();
    let user_id = resp.id.clone();

    let update = user::model::UpdateUserRequest {
        name: Some("Updated Name".to_string()),
        business_unit: Some("Engineering".to_string()),
        department: Some("Platform".to_string()),
        team: Some("Backend".to_string()),
    };
    user::service::update_user(&pool, &user_id, update)
        .await
        .unwrap();

    let detail = user::service::get_user_detail(&pool, &user_id)
        .await
        .unwrap();
    assert_eq!(detail.name, "Updated Name");
    assert_eq!(detail.business_unit.unwrap(), "Engineering");
}

// ─────────────────────────────────────────────
// Key revocation test
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_revoke_key() {
    let pool = setup_db().await;
    insert_test_admin(&pool,"owner").await;

    let req = user::model::CreateUserRequest {
        employee_id: "E001".to_string(),
        email: "user1@example.com".to_string(),
        name: "User 1".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    let resp = user::service::create_user(&secured(&pool), req,None).await.unwrap();
    let user_id = resp.id.clone();
    let sk = resp.secret_key.clone().unwrap();

    // Revoke the key
    secured(&pool).change("owner",&user_id,1,Change::Revoke).await.unwrap();

    // SK should be inactive
    let hash = auth::service::hash_sk(&sk);
    let found = auth::repository::find_active_sk_by_hash(&pool, &hash)
        .await
        .unwrap();
    if let Some((_, is_active)) = found {
        assert!(!is_active);
    }
}

// ─────────────────────────────────────────────
// Admin password update test
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_admin_password_update() {
    let pool = setup_db().await;

    let hash = auth::service::hash_password("oldpassword").unwrap();
    let admin = auth::repository::AdminUser {
        auth_version:1,
        id: "admin-1".to_string(),
        username: "testadmin".to_string(),
        password_hash: hash,
        display_name: "Test Admin".to_string(),
        role: "super_admin".to_string(),
        is_active: 1,
        last_login_at: None,
        created_at: "2026-01-01T00:00:00".to_string(),
        updated_at: "2026-01-01T00:00:00".to_string(),
    };
    auth::repository::insert_admin(&pool, &admin).await.unwrap();

    let new_hash = auth::service::hash_password("newpassword").unwrap();
    auth::repository::update_admin_password(&pool, "admin-1", &new_hash,1)
        .await
        .unwrap();

    let found = auth::repository::find_admin_by_id(&pool, "admin-1")
        .await
        .unwrap()
        .unwrap();
    assert!(auth::service::verify_password("newpassword", &found.password_hash).unwrap());
    assert!(!auth::service::verify_password("oldpassword", &found.password_hash).unwrap());
}

// ─────────────────────────────────────────────
// Admin delete test
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_admin_delete() {
    let pool = setup_db().await;
    insert_test_admin(&pool, "admin-1").await;

    auth::repository::delete_admin(&pool, "admin-1").await.unwrap();

    let found = auth::repository::find_admin_by_id(&pool, "admin-1")
        .await
        .unwrap();
    assert!(found.is_none());
}

// ─────────────────────────────────────────────
// Claude configuration tests
// ─────────────────────────────────────────────

#[test]
fn test_claude_upstream_config_deserialization() {
    let toml_str = r#"
        [claude_upstream]
        base_url = "https://api.anthropic.com"
        api_key = "sk-ant-test"
        auth_type = "x-api-key"
        timeout_secs = 300
        anthropic_version = "2023-06-01"
    "#;

    #[derive(serde::Deserialize)]
    struct Wrapper {
        claude_upstream: Option<config::ClaudeUpstreamConfig>,
    }
    let cfg: Wrapper = toml::from_str(toml_str).unwrap();
    let cu = cfg.claude_upstream.unwrap();
    assert_eq!(cu.base_url, "https://api.anthropic.com");
    assert_eq!(cu.api_key, "sk-ant-test");
    assert_eq!(cu.auth_type, "x-api-key");
    assert_eq!(cu.timeout_secs, 300);
    assert_eq!(cu.anthropic_version, "2023-06-01");
}

#[test]
fn test_claude_upstream_config_defaults() {
    let toml_str = r#"
        [claude_upstream]
        base_url = "https://api.anthropic.com"
        api_key = "sk-ant-test"
    "#;

    #[derive(serde::Deserialize)]
    struct Wrapper {
        claude_upstream: Option<config::ClaudeUpstreamConfig>,
    }
    let cfg: Wrapper = toml::from_str(toml_str).unwrap();
    let cu = cfg.claude_upstream.unwrap();
    assert_eq!(cu.auth_type, "x-api-key"); // default
    assert_eq!(cu.timeout_secs, 300);       // default
    assert_eq!(cu.anthropic_version, "2023-06-01"); // default
}

#[test]
fn test_claude_upstream_config_bearer_auth() {
    let toml_str = r#"
        [claude_upstream]
        base_url = "https://my-proxy.internal"
        api_key = "my-token"
        auth_type = "bearer"
    "#;

    #[derive(serde::Deserialize)]
    struct Wrapper {
        claude_upstream: Option<config::ClaudeUpstreamConfig>,
    }
    let cfg: Wrapper = toml::from_str(toml_str).unwrap();
    let cu = cfg.claude_upstream.unwrap();
    assert_eq!(cu.auth_type, "bearer");
}

#[test]
fn test_claude_upstream_config_optional_absent() {
    let toml_str = r#"
        [upstream]
        base_url = "https://api.openai.com"
        api_key = "sk-xxx"
        timeout_secs = 120
    "#;

    #[derive(serde::Deserialize)]
    struct Wrapper {
        #[serde(default)]
        claude_upstream: Option<config::ClaudeUpstreamConfig>,
    }
    let cfg: Wrapper = toml::from_str(toml_str).unwrap();
    assert!(cfg.claude_upstream.is_none());
}

// ─────────────────────────────────────────────
// Claude types integration tests
// ─────────────────────────────────────────────

#[test]
fn test_claude_request_full_passthrough() {
    // Round-trip a synthetic request including tools and extended thinking.
    let json = serde_json::json!({
        "model": "claude-opus-4-6",
        "max_tokens": 4096,
        "stream": true,
        "system": "You are a coding assistant.",
        "messages": [
            {"role": "user", "content": "Write a hello world in Rust"},
            {"role": "assistant", "content": "Here it is:"},
            {"role": "user", "content": "Now in Python"}
        ],
        "temperature": 0.3,
        "thinking": {"type": "enabled", "budget_tokens": 10000},
        "tools": [
            {"name": "read_file", "description": "Read a file", "input_schema": {"type": "object"}}
        ]
    });

    let req: claude::ClaudeMessagesRequest = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(req.model, "claude-opus-4-6");
    assert_eq!(req.stream, Some(true));
    assert_eq!(req.messages.len(), 3);

    // Re-serialize and check all fields survive
    let serialized = serde_json::to_value(&req).unwrap();
    assert_eq!(serialized.get("system").and_then(|v| v.as_str()), Some("You are a coding assistant."));
    assert_eq!(serialized.get("max_tokens").and_then(|v| v.as_i64()), Some(4096));
    assert_eq!(serialized.get("temperature").and_then(|v| v.as_f64()), Some(0.3));
    assert!(serialized.get("thinking").is_some());
    assert!(serialized.get("tools").is_some());
}

#[test]
fn test_claude_request_minimal_valid() {
    let json = serde_json::json!({
        "model": "claude-haiku-4-5",
        "messages": [{"role": "user", "content": "hi"}],
        "max_tokens": 10
    });
    let req: claude::ClaudeMessagesRequest = serde_json::from_value(json).unwrap();
    assert_eq!(req.model, "claude-haiku-4-5");
    assert_eq!(req.stream, None);
    assert_eq!(req.messages.len(), 1);
}

#[test]
fn test_claude_request_content_blocks() {
    // Claude supports array content with mixed types
    let json = serde_json::json!({
        "model": "claude-sonnet-4-6",
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": "What is in this image?"},
                {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBOR..."}}
            ]
        }],
        "max_tokens": 1024
    });
    let req: claude::ClaudeMessagesRequest = serde_json::from_value(json).unwrap();
    let content = req.messages[0].content.as_ref().unwrap();
    assert!(content.is_array());
    let blocks = content.as_array().unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].get("type").unwrap(), "text");
    assert_eq!(blocks[1].get("type").unwrap(), "image");
}

#[test]
fn test_claude_usage_billing_integration() {
    // Verify billing calculation works with Claude usage format
    let usage = claude::ClaudeUsage {
        input_tokens: 1_000_000,
        output_tokens: 500_000,
        cache_creation_input_tokens: None,
        cache_creation_input_tokens_1h: None,
        cache_read_input_tokens: None,
    };

    let cost = billing::service::calculate_cost(
        usage.get_input_tokens() as i64,
        usage.get_output_tokens() as i64,
        300, // input price per million
        600, // output price per million
    );
    // 1M * 300 / 1M + 500K * 600 / 1M = 300 + 300 = 600
    assert_eq!(cost, 600);
}

// ─────────────────────────────────────────────
// Claude model registration & quota tests
// ─────────────────────────────────────────────

#[tokio::test]
async fn test_claude_model_registration() {
    let pool = setup_db().await;

    add_model(&pool, "claude-sonnet-4-6", "Claude Sonnet 4.6", 300, 1500).await;
    add_model(&pool, "claude-opus-4-6", "Claude Opus 4.6", 1500, 7500).await;

    let models = model::repository::list_models(&pool).await.unwrap();
    let claude_models: Vec<_> = models.iter().filter(|m| m.model_name.starts_with("claude")).collect();
    assert_eq!(claude_models.len(), 2);

    // Verify pricing
    let sonnet = model::repository::find_model_by_name(&pool, "claude-sonnet-4-6").await.unwrap().unwrap();
    assert_eq!(sonnet.input_price_per_million_tokens_cents, 300);
    assert_eq!(sonnet.output_price_per_million_tokens_cents, 1500);
    assert!(!sonnet.is_enabled);

    // Enable and verify
    model::repository::enable_model(&pool, &sonnet.id).await.unwrap();
    let sonnet = model::repository::find_model_by_name(&pool, "claude-sonnet-4-6").await.unwrap().unwrap();
    assert!(sonnet.is_enabled);
}

#[tokio::test]
async fn test_claude_usage_record_with_quota() {
    let pool = setup_db().await;

    // Setup: create user via service (consistent with existing tests)
    let req = user::model::CreateUserRequest {
        employee_id: "EMP-C001".to_string(),
        email: "claude-user@test.com".to_string(),
        name: "Claude User".to_string(),
        business_unit: None,
        department: None,
        team: None,
    };
    let resp = user::service::create_user(&secured(&pool), req,None).await.unwrap();
    let user_id = resp.id.clone();

    add_model(&pool, "claude-sonnet-4-6", "Sonnet", 300, 1500).await;

    // Record Claude usage
    let request_id = uuid::Uuid::new_v4().to_string();
    let total_cost = billing::service::calculate_cost(1000, 500, 300, 1500);

    billing::service::record_usage(
        &pool,
        &uuid::Uuid::new_v4().to_string(),
        &user_id,
        "claude-sonnet-4-6",
        &request_id,
        1000, 500,
        total_cost,
        Some(250),
        Some(200),
        None,
    ).await.unwrap();

    // Verify usage record exists via query
    let query = billing::model::UsageQuery {
        settlement_status: None,
        user_id: Some(user_id.clone()),
        search: None,
        model_name: Some("claude-sonnet-4-6".to_string()),
        start: None,
        end: None,
        page: Some(1),
        page_size: Some(10),
    };
    let (records, total) = billing::repository::list_usage_records(&pool, &query)
        .await
        .unwrap();
    assert_eq!(total, 1);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].model_name, "claude-sonnet-4-6");
    assert_eq!(records[0].input_tokens, 1000);
    assert_eq!(records[0].output_tokens, 500);
    assert_eq!(records[0].total_cost_cents, total_cost);
}

#[tokio::test]
async fn test_statistics_user_ranking_pagination_total() {
    let pool = setup_db().await;
    seed_usage_data(&pool).await; // 2 users with usage (u1, u2)

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    // page 1 with page_size 1: only 1 row returned, but total counts ALL matching users
    let (rows_p1, total_p1) =
        statistics::repository::query_user_ranking(&pool, start, end, "cost", None, None, None, 1, 1, "USD", 7.0)
            .await
            .unwrap();
    assert_eq!(rows_p1.len(), 1, "page_size=1 should return a single row");
    assert_eq!(total_p1, 2, "total must count all users, not just the page");

    // page 2 returns the second user; total unchanged
    let (rows_p2, total_p2) =
        statistics::repository::query_user_ranking(&pool, start, end, "cost", None, None, None, 2, 1, "USD", 7.0)
            .await
            .unwrap();
    assert_eq!(rows_p2.len(), 1, "page 2 should return the next user");
    assert_eq!(total_p2, 2);
    assert_ne!(
        rows_p1[0].user_id, rows_p2[0].user_id,
        "page 2 must be a different user than page 1"
    );
}

#[tokio::test]
async fn test_billing_openai_input_excludes_cache_no_double_count() {
    use tokreef::openai::types::Usage;
    // The 1,000 prompt tokens include 980 cache hits.
    let json = r#"{
        "prompt_tokens": 1000,
        "completion_tokens": 50,
        "total_tokens": 1050,
        "prompt_tokens_details": {"cached_tokens": 980}
    }"#;
    let usage: Usage = serde_json::from_str(json).unwrap();

    let input_tokens = usage.get_non_cached_input_tokens() as i64;
    let cache_hit = usage.get_cache_hit_tokens() as i64;
    assert_eq!(input_tokens, 20);
    assert_eq!(cache_hit, 980);

    // Apply separate rates to fresh input and cache hits.
    let input_price = 300;
    let cache_price = 30;
    let cost = billing::service::calculate_total_cost_microcents(&[
        (input_tokens, input_price),
        (cache_hit, cache_price),
    ]);
    // The cached portion must be charged only once.
    assert_eq!(cost, 20 * input_price + 980 * cache_price);
    // Sanity: this is far less than the old double-counting cost.
    let old_double_counted = 1000 * input_price + 980 * cache_price;
    assert!(cost < old_double_counted);
}

// ─────────────────────────────────────────────
// System config hot-reload tests
//
// These cover the `*_live` state on AppState: an admin save must take effect
// in-process (no restart) and must land on disk, and the restart flag must
// stay reserved for the two settings that really are baked in at startup.
// ─────────────────────────────────────────────

use tokreef::auth::AppState;
use tokreef::system_config;
use axum::extract::State;
use std::sync::Arc;

/// Build an AppState backed by an in-memory DB and a throwaway config file.
/// Returns the state plus the TempDir, which must be kept alive by the caller.
async fn setup_config_state(boot_toml: &str) -> (Arc<AppState>, tempfile::TempDir) {
    let pool = setup_db().await;
    insert_test_admin(&pool, "cfg-admin").await;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    tokreef::infrastructure::settings::atomic_write(&path,boot_toml.as_bytes()).unwrap();

    let mut cfg: config::AppConfig = toml::from_str(boot_toml).unwrap();
    cfg.config_file_path = path.to_string_lossy().to_string();


    let state = Arc::new(AppState::new(Box::new(tokreef::infrastructure::settings::TomlFile),cfg, tokreef::infrastructure::sqlite::stores(pool,keys()), tokreef::infrastructure::moka::local_caches(),7.0,"USD".into()));
    (state, dir)
}

fn cfg_admin() -> auth::middleware::AdminAuth {
    auth::middleware::AdminAuth {
        admin_id: "cfg-admin".to_string(),
        username: "admin-cfg-admin".to_string(),
        role: "super_admin".to_string(),
    }
}

const BOOT_TOML: &str = r#"
[server]
proxy_addr = "127.0.0.1:0"
admin_addr = "127.0.0.1:0"
timezone = "Asia/Shanghai"

[upstream]
base_url = "https://boot.example"
api_key = "sk-boot"
timeout_secs = 120
price_sync_cron_hour = 2

[auth]
jwt_secret = "boot-secret"
jwt_expire_hours = 24

[observability]
request_logging_enabled = false
debug_mode = false

[observability.logging]
dir = "/tmp/logs"
level = "info"
format = "json"
retention_days = 14
"#;

async fn update_cfg(
    state: &Arc<AppState>,
    body: serde_json::Value,
) -> serde_json::Value {
    let req: config::SystemConfigUpdateRequest = serde_json::from_value(body).unwrap();
    let resp = system_config::handler::update_system_config(
        State(state.clone()),
        cfg_admin(),
        axum::Json(req),
    )
    .await
    .expect("update_system_config failed");
    resp.0
}

fn saved_toml(state: &AppState) -> toml::Value {
    let path = state.runtime.config.config_override_path();
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn test_upstream_applies_without_restart() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    let out = update_cfg(
        &state,
        serde_json::json!({
            "upstream": {
                "base_url": "https://changed.example",
                "api_key": "sk-changed",
                "timeout_secs": 45
            }
        }),
    )
    .await;

    // No restart owed for an upstream change.
    assert_eq!(out["restart_required"], serde_json::json!(false));

    // Live state — this is what proxy/transport.rs reads on every request.
    let live = state.runtime.upstream_live.read().unwrap().clone();
    assert_eq!(live.base_url, "https://changed.example");
    assert_eq!(live.api_key, "sk-changed");
    assert_eq!(live.timeout_secs, 45);
    assert!(out["config"]["upstream"].get("price_sync_cron_hour").is_none());

    // The startup snapshot must stay untouched, so a stale read is detectable.
    assert_eq!(state.runtime.config.upstream.base_url, "https://boot.example");

    // And it must be persisted for the next boot.
    let disk = saved_toml(&state);
    assert_eq!(disk["upstream"]["base_url"].as_str(), Some("https://changed.example"));
}

#[tokio::test]
async fn test_masked_api_key_keeps_current_value() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    update_cfg(
        &state,
        serde_json::json!({
            "upstream": {
                "base_url": "https://boot.example/",
                "api_key": config::SENSITIVE_MASK,
                "timeout_secs": 45
            }
        }),
    )
    .await;

    let live = state.runtime.upstream_live.read().unwrap().clone();
    assert_eq!(live.base_url, "https://boot.example/");
    assert_eq!(live.timeout_secs, 45);
    // The mask must never be persisted or applied as a real key.
    assert_eq!(live.api_key, "sk-boot");
    let disk = saved_toml(&state);
    assert_eq!(disk["upstream"]["api_key"].as_str(), Some("sk-boot"));
}

#[tokio::test]
async fn test_jwt_expire_change_is_not_a_rotation() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    let out = update_cfg(
        &state,
        serde_json::json!({
            "auth": { "jwt_secret": config::SENSITIVE_MASK, "jwt_expire_hours": 48 }
        }),
    )
    .await;

    assert_eq!(out["jwt_secret_rotated"], serde_json::json!(false));
    let live = state.runtime.auth_live.read().unwrap().clone();
    assert_eq!(live.jwt_secret, "boot-secret", "masked secret must be preserved");
    assert_eq!(live.jwt_expire_hours, 48);
}

#[tokio::test]
async fn test_auth_save_preserves_init_admin_credentials() {
    // The [auth] table also holds init_admin_username / init_admin_password,
    // which the UI never sends. Saving the session tab must not drop them —
    // otherwise a later boot against an empty DB recreates the initial admin
    // from the defaults.
    let boot = BOOT_TOML.replace(
        "jwt_expire_hours = 24",
        "jwt_expire_hours = 24\ninit_admin_username = \"ops\"\ninit_admin_password = \"s3cret-bootstrap\"",
    );
    let (state, _dir) = setup_config_state(&boot).await;
    assert_eq!(state.runtime.config.auth.init_admin_password, "s3cret-bootstrap");

    update_cfg(
        &state,
        serde_json::json!({
            "auth": { "jwt_secret": "rotated-nonproduction-01234567890123456789", "jwt_expire_hours": 12 }
        }),
    )
    .await;

    let disk = saved_toml(&state);
    assert_eq!(disk["auth"]["jwt_secret"].as_str(), Some("rotated-nonproduction-01234567890123456789"));
    assert_eq!(
        disk["auth"]["init_admin_username"].as_str(),
        Some("ops"),
        "init_admin_username was dropped from the config file"
    );
    assert_eq!(
        disk["auth"]["init_admin_password"].as_str(),
        Some("s3cret-bootstrap"),
        "init_admin_password was dropped from the config file"
    );

    // Reloading the saved file must not fall back to the built-in defaults.
    let reloaded: config::AppConfig =
        toml::from_str(&std::fs::read_to_string(state.runtime.config.config_override_path()).unwrap())
            .unwrap();
    assert_eq!(reloaded.auth.init_admin_password, "s3cret-bootstrap");
    assert_ne!(reloaded.auth.init_admin_password, "changeme");
}

#[tokio::test]
async fn test_jwt_secret_rotation_is_flagged_and_applied() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    // A token minted with the boot secret verifies before the rotation.
    let token = auth::service::create_jwt(1,"u1", "u1", "super_admin", "boot-secret", 24).unwrap();
    assert!(auth::service::verify_jwt(&token, &state.runtime.auth_live.read().unwrap().jwt_secret).is_ok());

    let out = update_cfg(
        &state,
        serde_json::json!({
            "auth": { "jwt_secret": "rotated-secret-nonproduction-01234567890123456789", "jwt_expire_hours": 24 }
        }),
    )
    .await;

    assert_eq!(out["jwt_secret_rotated"], serde_json::json!(true));
    assert_eq!(state.runtime.auth_live.read().unwrap().jwt_secret, "rotated-secret-nonproduction-01234567890123456789");
    // The old token must stop verifying immediately — no restart involved.
    assert!(
        auth::service::verify_jwt(&token, &state.runtime.auth_live.read().unwrap().jwt_secret).is_err(),
        "tokens signed with the old secret must be rejected right away"
    );
}

#[tokio::test]
async fn test_claude_upstream_applies_without_restart() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;
    assert!(state.runtime.claude_upstream_live.read().unwrap().is_none());

    let out = update_cfg(
        &state,
        serde_json::json!({
            "claude_upstream": {
                "base_url": "https://claude.example",
                "api_key": "sk-claude",
                "auth_type": "x-api-key",
                "timeout_secs": 300,
                "anthropic_version": "2023-06-01"
            }
        }),
    )
    .await;

    assert_eq!(out["restart_required"], serde_json::json!(false));
    let live = state.runtime.claude_upstream_live.read().unwrap().clone().unwrap();
    assert_eq!(live.base_url, "https://claude.example");
    assert_eq!(live.api_key, "sk-claude");
}

#[tokio::test]
async fn test_restart_flag_only_for_logging_and_clears_on_revert() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    let obs = |level: &str, format: &str| {
        serde_json::json!({
            "observability": {
                "request_logging_enabled": true,
                "debug_mode": true,
                "first_message_max_chars": 200,
                "error_detail_max_chars": 500,
                "logging": {
                    "dir": "/tmp/logs", "level": level,
                    "format": format, "retention_days": 14
                }
            }
        })
    };

    // Flags only — hot-reloadable, no restart owed.
    let out = update_cfg(&state, obs("info", "json")).await;
    assert_eq!(out["restart_required"], serde_json::json!(false));
    assert!(state.runtime.obs_live.read().unwrap().debug_mode, "flag must apply live");

    // Level differs from the subscriber built at boot — restart owed.
    let out = update_cfg(&state, obs("debug", "json")).await;
    assert_eq!(out["restart_required"], serde_json::json!(true));

    // Reverting must clear it rather than latching until reload.
    let out = update_cfg(&state, obs("info", "json")).await;
    assert_eq!(
        out["restart_required"],
        serde_json::json!(false),
        "reverting the log level should clear the pending-restart flag"
    );

    // Format is the other baked-in setting.
    let out = update_cfg(&state, obs("info", "pretty")).await;
    assert_eq!(out["restart_required"], serde_json::json!(true));
}

#[tokio::test]
async fn test_logging_dir_change_does_not_demand_restart() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    // `dir` is never read by init_tracing (logs go to stdout), so changing it
    // must not raise a restart prompt for something that does nothing.
    let out = update_cfg(
        &state,
        serde_json::json!({
            "observability": {
                "request_logging_enabled": false,
                "debug_mode": false,
                "first_message_max_chars": 200,
                "error_detail_max_chars": 500,
                "logging": {
                    "dir": "/tmp/somewhere-else", "level": "info",
                    "format": "json", "retention_days": 14
                }
            }
        }),
    )
    .await;
    assert_eq!(out["restart_required"], serde_json::json!(false));
}

/// Must be multi-threaded: the read-modify-write in `update_system_config` is
/// entirely synchronous, so on a current-thread runtime two tasks can never
/// interleave inside it and this would pass even with the lock removed. The
/// real server runs a multi-thread runtime, where they genuinely race.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_concurrent_saves_of_different_sections_both_persist() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;
    const ROUNDS: usize = 60;

    // Two writers hammering different sections. Without config_write_lock one
    // writer's file read predates the other's write, so its write-back drops
    // the other section from disk while that section stays live in memory.
    let up = {
        let state = state.clone();
        tokio::spawn(async move {
            for i in 0..ROUNDS {
                update_cfg(
                    &state,
                    serde_json::json!({
                        "upstream": {
                            "base_url": format!("https://u{}.example", i),
                            "api_key": "sk-concurrent",
                            "timeout_secs": 90
                        }
                    }),
                )
                .await;
            }
        })
    };
    let sso = {
        let state = state.clone();
        tokio::spawn(async move {
            for i in 0..ROUNDS {
                update_cfg(
                    &state,
                    serde_json::json!({
                        "sso": {
                            "enabled": true,
                            "header_name": format!("X-Emp-{}", i),
                            "login_url": "https://sso.example"
                        }
                    }),
                )
                .await;
            }
        })
    };
    up.await.unwrap();
    sso.await.unwrap();

    // Neither section may have been dropped from disk by the other's write-back.
    let disk = saved_toml(&state);
    assert_eq!(
        disk["upstream"]["base_url"].as_str(),
        Some(format!("https://u{}.example", ROUNDS - 1)).as_deref(),
        "upstream section clobbered by a concurrent save"
    );
    assert_eq!(
        disk["sso"]["header_name"].as_str(),
        Some(format!("X-Emp-{}", ROUNDS - 1)).as_deref(),
        "sso section clobbered by a concurrent save"
    );

    // Disk and live state must not have diverged.
    assert_eq!(
        state.runtime.upstream_live.read().unwrap().base_url,
        disk["upstream"]["base_url"].as_str().unwrap(),
        "live upstream diverged from what is on disk"
    );
    assert_eq!(
        state.runtime.sso_live.read().unwrap().header_name,
        disk["sso"]["header_name"].as_str().unwrap(),
        "live sso diverged from what is on disk"
    );
}

#[tokio::test]
async fn test_get_config_reports_live_values_and_restart_state() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;

    update_cfg(
        &state,
        serde_json::json!({
            "upstream": {
                "base_url": "https://live.example",
                "api_key": "sk-live",
                "timeout_secs": 60
            }
        }),
    )
    .await;

    let resp = system_config::handler::get_system_config(State(state.clone()), cfg_admin())
        .await
        .expect("get_system_config failed")
        .0;

    // GET must show what the process is actually using, not the boot snapshot.
    assert_eq!(resp["config"]["upstream"]["base_url"].as_str(), Some("https://live.example"));
    // And it must carry the restart state so a page reload keeps the banner honest.
    assert_eq!(resp["restart_required"], serde_json::json!(false));
}

#[tokio::test]
async fn test_user_ranking_cny_cost_display_currency() {
    let pool = setup_db().await;
    insert_test_user(&pool, "u-cny", "E-CNY", "cny@test.com").await;
    // 700 CNY fen spent on a CNY model
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at, currency) \
         VALUES ('r-cny', 'u-cny', 'glm-5.2', 'req-cny', 100, 100, 700, \
         '2026-01-01T00:00:00', 200, '2026-01-01T00:00:00', 'CNY')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    // Display USD by rounding up 700 / 7 to 100 cents.
    let (rows_usd, _) =
        statistics::repository::query_user_ranking(&pool, start, end, "cost", None, None, None, 1, 20, "USD", 7.0)
            .await
            .unwrap();
    assert_eq!(rows_usd[0].total_cost_cents, 100);

    // Display CNY: native amount unchanged
    let (rows_cny, _) =
        statistics::repository::query_user_ranking(&pool, start, end, "cost", None, None, None, 1, 20, "CNY", 7.0)
            .await
            .unwrap();
    assert_eq!(rows_cny[0].total_cost_cents, 700);
}

#[tokio::test]
async fn test_department_stats_display_currency_conversion() {
    let pool = setup_db().await;
    insert_test_user_with_org(&pool, "d1", "E-D1", "d1@test.com", "BU1", "Dept1").await;
    // 700 CNY fen on a CNY model
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at, currency) \
         VALUES ('dr-cny', 'd1', 'glm-5.2', 'rq-dc', 100, 100, 700, \
         '2026-01-01T00:00:00', 200, '2026-01-01T00:00:00', 'CNY')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let start = "2000-01-01T00:00:00";
    let end = "2099-12-31T23:59:59";

    // USD display: 700 / 7 (ceil) = 100
    let groups_usd =
        statistics::repository::query_department_stats(&pool, start, end, "department", "USD", 7.0)
            .await
            .unwrap();
    assert_eq!(groups_usd[0].total_cost_cents, 100);
    // single group → 100% of the (equally converted) total
    assert!((groups_usd[0].cost_percentage - 100.0).abs() < 0.001);

    // CNY display: native 700 unchanged
    let groups_cny =
        statistics::repository::query_department_stats(&pool, start, end, "department", "CNY", 7.0)
            .await
            .unwrap();
    assert_eq!(groups_cny[0].total_cost_cents, 700);
    assert!((groups_cny[0].cost_percentage - 100.0).abs() < 0.001);
}

#[tokio::test]
async fn test_overview_display_cny_multiplies_usd_rows() {
    let pool = setup_db().await;
    insert_test_user(&pool, "o-usd", "E-OUSD", "ousd@test.com").await;
    // 200 USD cents on a USD model
    sqlx::query(
        "INSERT INTO usage_records (id, user_id, model_name, request_id, \
         input_tokens, output_tokens, total_cost_cents, \
         request_timestamp, status_code, created_at, currency) \
         VALUES ('ov-usd', 'o-usd', 'gpt-4o', 'rq-ov', 200, 200, 200, \
         '2026-01-01T00:00:00', 200, '2026-01-01T00:00:00', 'USD')",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Display CNY: USD row ×7 = 1400
    let overview = statistics::repository::query_overview(
        &pool,
        "2000-01-01T00:00:00",
        "2099-12-31T23:59:59",
        "CNY",
        7.0,
    )
    .await
    .unwrap();
    assert_eq!(overview.total_cost_cents, 1400);
}

// ---------------------------------------------------------------------------
// SSO exchange (token → API-Key) provisioning
// ---------------------------------------------------------------------------

#[test]
fn test_sso_user_info_tolerates_explicit_nulls() {
    // An SSO provider may explicitly return null for optional fields.
    let info: auth::sso::SsoUserInfo = serde_json::from_str(
        r#"{"employee_id":"test-user-null","email":null,"name":null,"department":null,"business_unit":null,"team":null}"#,
    )
    .unwrap();
    assert_eq!(info.employee_id, "test-user-null");
    assert_eq!(info.email, "");
    assert_eq!(info.name, "");
    assert_eq!(info.department, None);

    // Missing fields entirely must also work.
    let info: auth::sso::SsoUserInfo =
        serde_json::from_str(r#"{"employee_id":"test-user-omitted"}"#).unwrap();
    assert_eq!(info.email, "");
    assert_eq!(info.name, "");
}

fn sso_info(employee_id: &str, email: &str, name: &str) -> auth::sso::SsoUserInfo {
    auth::sso::SsoUserInfo {
        auth_time:None,employee_id: employee_id.to_string(),
        email: email.to_string(),
        name: name.to_string(),
        business_unit: None,
        department: None,
        team: None,
    }
}

#[tokio::test]
async fn test_sso_provision_creates_new_user() {
    let pool = setup_db().await;

    let (resp, key) =
        exchange(&pool, sso_info("u_1", "", ""), "customer-sso.local")
            .await
            .unwrap();

    assert_eq!(resp.employee_id, "u_1");
    // email synthesized from employee_id + default domain when SSO omits it
    assert_eq!(resp.email, "u_1@customer-sso.local");
    // name falls back to employee_id
    assert_eq!(resp.name, "u_1");
    assert!(key.starts_with("sk-tr-"));
    // the one-time secret must not leak inside the user object
    assert!(resp.secret_key.is_none());
}

#[tokio::test]
async fn test_sso_provision_is_idempotent_for_existing_user() {
    let pool = setup_db().await;

    let (_r1, key1) =
        exchange(&pool, sso_info("u_2", "a@x.com", "Alice"), "x.local")
            .await
            .unwrap();
    let (_r2, key2) =
        exchange(&pool, sso_info("u_2", "a@x.com", "Alice"), "x.local")
            .await
            .unwrap();

    // same user logging in again gets the same key back
    assert_eq!(key1, key2);
}

#[tokio::test]
async fn test_sso_does_not_reissue_revoked_key() {
    let pool = setup_db().await;
    insert_test_admin(&pool,"owner").await;

    let (r1, key1) =
        exchange(&pool, sso_info("u_3", "b@x.com", "Bob"), "x.local")
            .await
            .unwrap();

    // Revoke the user's active key, then log in again.
    secured(&pool).change("owner",&r1.id,1,Change::Revoke).await.unwrap();

    assert!(exchange(&pool,sso_info("u_3","b@x.com","Bob"),"x.local").await.is_err());
    assert!(!secured(&pool).has_key(&r1.id).await.unwrap());
    assert!(secured(&pool).authenticate(&auth::service::hash_sk(&key1)).await.unwrap().is_none());
}

#[tokio::test]
async fn test_sso_provision_rejects_inactive_user() {
    let pool = setup_db().await;
    insert_test_admin(&pool,"owner").await;

    let (r1, _key1) =
        exchange(&pool, sso_info("u_4", "c@x.com", "Carol"), "x.local")
            .await
            .unwrap();

    secured(&pool).change("owner",&r1.id,1,Change::Disable).await.unwrap();

    let result =
        exchange(&pool, sso_info("u_4", "c@x.com", "Carol"), "x.local")
            .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn test_sso_provision_missing_email_no_domain_errors() {
    let pool = setup_db().await;

    // New user, SSO gave no email, and no fallback domain configured → error.
    let result =
        exchange(&pool, sso_info("u_5", "", ""), "").await;
    assert!(result.is_err());
}

#[test]
fn test_filter_forward_headers_whitelist_only() {
    use axum::http::HeaderMap;

    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer tok".parse().unwrap());
    headers.insert("x-secret-internal", "leak".parse().unwrap());

    // Whitelist uses different casing than the actual header — must still match.
    let whitelist = vec!["Authorization".to_string()];
    let out = auth::sso::filter_forward_headers(&headers, &whitelist);

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, "Authorization");
    assert_eq!(out[0].1, "Bearer tok");
}

#[test]
fn test_sso_error_status_mapping() {
    use axum::response::IntoResponse;
    use reqwest::StatusCode;

    let code = |s: StatusCode| auth::sso::sso_error_from_status(s).into_response().status().as_u16();

    // token invalid: SSO 401 → our 401
    assert_eq!(code(StatusCode::UNAUTHORIZED), 401);
    // customer SSO 5xx → unified 500 (SSO-side failure)
    assert_eq!(code(StatusCode::INTERNAL_SERVER_ERROR), 500);
    assert_eq!(code(StatusCode::SERVICE_UNAVAILABLE), 500);
    // unexpected non-2xx/401 → 500 as well
    assert_eq!(code(StatusCode::NOT_FOUND), 500);
}

// Audit accounts, role migration and permission checks.
fn audit_test_state(pool: sqlx::SqlitePool) -> std::sync::Arc<auth::AppState> {
    let cfg = config::AppConfig::default();
    Arc::new(AppState::new(Box::new(tokreef::infrastructure::settings::TomlFile),cfg, tokreef::infrastructure::sqlite::stores(pool,keys()), tokreef::infrastructure::moka::local_caches(),7.0,"USD".into()))
}

#[tokio::test]
async fn test_auditor_permissions_and_disabled_session() {
    use axum::{
        extract::FromRequestParts,
        http::{Method, Request},
    };
    let pool = setup_db().await;
    insert_test_admin(&pool, "audit").await;

    sqlx::query("UPDATE admin_users SET role = 'auditor' WHERE id = 'audit'")
        .execute(&pool)
        .await
        .unwrap();
    let state = audit_test_state(pool.clone());
    let token = auth::service::create_jwt(1,
        "audit",
        "audit",
        "auditor",
        &state.runtime.config.auth.jwt_secret,
        1,
    )
    .unwrap();
    // The ordinary administrator signing key must not validate auditor tokens.
    assert!(jsonwebtoken::decode::<auth::service::JwtClaims>(
        &token,
        &jsonwebtoken::DecodingKey::from_secret(state.runtime.config.auth.jwt_secret.as_bytes()).unwrap(),
        &jsonwebtoken::Validation::default()
    )
    .is_err());
    for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
        for path in [
            "/admin/v1/users",
            "/admin/v1/models",
            "/admin/v1/quotas/global",
            "/admin/v1/system/restart",
            "/admin/v1/auditors",
            "/admin/v1/users/audit/rotate-key",
            "/admin/v1/grants",
            "/admin/v1/org/nodes",
            "/admin/v1/model-access/presets",
        ] {
            let (mut parts, _) = Request::builder()
                .method(method.clone())
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .body(())
                .unwrap()
                .into_parts();
            let result = auth::middleware::AdminAuth::from_request_parts(&mut parts, &state).await;
            assert!(
                matches!(result, Err(tokreef::error::AppError::Forbidden(_))),
                "{method} {path}"
            );
        }
    }
    for path in [
        "/admin/v1/usage",
        "/admin/v1/usage/export",
        "/admin/v1/stats/overview",
        "/admin/v1/users/audit",
        "/admin/v1/audit-log",
    ] {
        let (mut parts, _) = Request::builder()
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .body(())
            .unwrap()
            .into_parts();
        assert!(
            auth::middleware::AdminAuth::from_request_parts(&mut parts, &state)
                .await
                .is_ok(),
            "{path}"
        );
    }
    for path in [
        "/admin/v1/system-config",
        "/admin/v1/users/import/batch/result",
        "/admin/v1/auditors",
        "/admin/v1/org/nodes",
        "/admin/v1/grants",
        "/admin/v1/model-access/presets",
        "/admin/v1/grants",
    ] {
        let (mut parts, _) = Request::builder()
            .uri(path)
            .header("authorization", format!("Bearer {token}"))
            .body(())
            .unwrap()
            .into_parts();
        assert!(
            auth::middleware::AdminAuth::from_request_parts(&mut parts, &state)
                .await
                .is_err(),
            "{path}"
        );
    }
    assert!(auth::middleware::role_allows(
        "auditor",
        &Method::POST,
        "/admin/v1/auth/change-password"
    ));
    sqlx::query("UPDATE admin_users SET is_active = 0 WHERE id = 'audit'")
        .execute(&pool)
        .await
        .unwrap();
    let (mut parts, _) = Request::builder()
        .uri("/admin/v1/usage")
        .header("authorization", format!("Bearer {token}"))
        .body(())
        .unwrap()
        .into_parts();
    assert!(matches!(
        auth::middleware::AdminAuth::from_request_parts(&mut parts, &state).await,
        Err(tokreef::error::AppError::Unauthorized(_))
    ));
}

#[tokio::test]
async fn test_auditor_account_management_and_secret_redaction() {
    use axum::{
        extract::{Path, State},
        Json,
    };
    let pool = setup_db().await;
    insert_test_admin(&pool, "owner").await;

    let state = audit_test_state(pool.clone());
    let owner = || auth::middleware::AdminAuth {
        admin_id: "owner".into(),
        username: "owner".into(),
        role: "super_admin".into(),
    };
    let ordinary = auth::middleware::AdminAuth {
        role: "admin".into(),
        ..owner()
    };
    assert!(auth::accounts::list(ordinary, State(state.clone()))
        .await
        .is_err());
    let created = auth::accounts::create(
        owner(),
        State(state.clone()),
        Json(auth::accounts::CreateAuditor {
            username: "audit-reader".into(),
            display_name: "Audit Reader".into(),
            password: "audit-password".into(),
        }),
    )
    .await
    .unwrap()
    .0;
    let id = created["id"].as_str().unwrap();
    let accounts = auth::accounts::list(owner(), State(state.clone()))
        .await
        .unwrap()
        .0;
    assert_eq!(accounts["accounts"][0]["role"], "auditor");
    assert!(accounts["accounts"][0].get("password_hash").is_none());
    let _ = auth::accounts::set_active(
        owner(),
        State(state.clone()),
        Path(id.to_string()),
        Json(auth::accounts::SetActive { is_active: false }),
    )
    .await
    .unwrap();
    assert_eq!(
        auth::repository::find_admin_by_id(&pool, id)
            .await
            .unwrap()
            .unwrap()
            .is_active,
        0
    );
    let created_user = user::service::create_user(
        &secured(&pool),
        user::model::CreateUserRequest {
            employee_id: "AUDIT001".into(),
            email: "audit-test@example.com".into(),
            name: "Test User".into(),
            business_unit: None,
            department: None,
            team: None,
        },
        None,
    )
    .await
    .unwrap();
    let auditor = auth::middleware::AdminAuth {
        role: "auditor".into(),
        ..owner()
    };
    let redacted =
        user::handler::get_user_handler(State(state.clone()), auditor, Path(created_user.id.clone()))
            .await
            .unwrap()
            .0;
    assert!(redacted.secret_key.is_none());
    assert!(redacted.sk_prefix.is_none());
    let query = || user::model::UserListQuery {
        org_node_id: None,
        search: None,
        business_unit: None,
        department: None,
        team: None,
        is_active: None,
        page: 1,
        page_size: 20,
    };
    let auditor = auth::middleware::AdminAuth {
        role: "auditor".into(),
        ..owner()
    };
    let list =
        user::handler::list_users_handler(State(state.clone()), auditor, axum::extract::Query(query()))
            .await
            .unwrap()
            .0;
    assert!(!list.users.is_empty());
    for item in list.users {
        let value = serde_json::to_value(item).unwrap();
        assert!(value.get("sk_prefix").is_none());
        assert!(value.get("secret_key").is_none());
    }
    let list =
        user::handler::list_users_handler(State(state.clone()), owner(), axum::extract::Query(query()))
            .await
            .unwrap()
            .0;
    assert!(list.users.iter().any(|item| item.sk_prefix.is_some()));
    let original = user::handler::get_user_handler(State(state.clone()), owner(), Path(created_user.id))
        .await
        .unwrap()
        .0;
    assert!(original.secret_key.is_none());
}

#[tokio::test]
async fn test_config_secrets_are_write_only_and_masks_round_trip() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;
    let saved = update_cfg(&state, serde_json::json!({
        "upstream": { "base_url": "https://one.example", "api_key": "test-upstream-private" },
        "claude_upstream": { "base_url": "https://two.example", "api_key": "test-claude-private" },
        "auth": { "jwt_secret": "test-jwt-private-nonproduction-01234567890123456789", "jwt_expire_hours": 6 }
    })).await;
    let fetched = system_config::handler::get_system_config(State(state.clone()), cfg_admin())
        .await.unwrap().0;
    for response in [&saved, &fetched] {
        let view = &response["config"];
        assert_eq!(view["upstream"]["api_key"], config::SENSITIVE_MASK);
        assert_eq!(view["claude_upstream"]["api_key"], config::SENSITIVE_MASK);
        assert_eq!(view["auth"]["jwt_secret"], config::SENSITIVE_MASK);
        assert!(view["auth"].get("init_admin_password").is_none());
        for secret in ["test-upstream-private", "test-claude-private", "test-jwt-private-nonproduction-01234567890123456789"] {
            assert!(!response.to_string().contains(secret));
        }
    }
    let mut next = fetched["config"].clone();
    next["auth"]["jwt_expire_hours"] = serde_json::json!(12);
    next["claude_upstream"]["timeout_secs"] = serde_json::json!(45);
    let round_trip = update_cfg(&state, next).await;
    assert_eq!(round_trip["jwt_secret_rotated"], false);
    assert_eq!(round_trip["config"]["auth"]["jwt_expire_hours"], 12);
    let disk = saved_toml(&state);
    assert_eq!(disk["upstream"]["api_key"].as_str(), Some("test-upstream-private"));
    assert_eq!(disk["claude_upstream"]["api_key"].as_str(), Some("test-claude-private"));
    assert_eq!(disk["auth"]["jwt_secret"].as_str(), Some("test-jwt-private-nonproduction-01234567890123456789"));
    assert_eq!(state.runtime.claude_upstream_live.read().unwrap().as_ref().unwrap().api_key, "test-claude-private");
}

#[tokio::test]
async fn test_config_distinguishes_unset_from_masked_credentials() {
    let (state, _dir) = setup_config_state(&BOOT_TOML.replace("sk-boot", "")).await;
    let view = system_config::handler::get_system_config(State(state), cfg_admin())
        .await.unwrap().0;
    assert_eq!(view["config"]["upstream"]["api_key"], "");
    assert!(view["config"]["claude_upstream"].is_null());
    assert_eq!(view["config"]["auth"]["jwt_secret"], config::SENSITIVE_MASK);
}

#[tokio::test]
async fn test_changed_upstream_requires_new_key_before_test_or_save() {
    let (state, _dir) = setup_config_state(BOOT_TOML).await;
    update_cfg(&state, serde_json::json!({
        "claude_upstream": {"base_url": "https://claude.example", "api_key": "test-claude"}
    })).await;
    let before = saved_toml(&state);
    for key in [None, Some(""), Some("  "), Some(config::SENSITIVE_MASK)] {
        let mut replacement = serde_json::json!({"base_url": "https://changed.example"});
        if let Some(key) = key {
            replacement["api_key"] = serde_json::json!(key);
        }
        let result = system_config::handler::test_upstream(
            State(state.clone()), cfg_admin(), replacement.to_string(),
        ).await;
        assert!(matches!(result, Err(tokreef::error::AppError::BadRequest(_))));
        for section in ["upstream", "claude_upstream"] {
            let mut req = serde_json::json!({});
            req[section] = replacement.clone();
            // A missing Claude key is rejected by its required field at deserialization.
            if section == "claude_upstream" && key.is_none() {
                assert!(serde_json::from_value::<config::SystemConfigUpdateRequest>(req).is_err());
                continue;
            }
            let result = system_config::handler::update_system_config(
                State(state.clone()), cfg_admin(), axum::Json(serde_json::from_value(req).unwrap()),
            ).await;
            assert!(matches!(result, Err(tokreef::error::AppError::BadRequest(_))));
        }
    }
    assert_eq!(before, saved_toml(&state));
    assert_eq!(state.runtime.upstream_live.read().unwrap().base_url, "https://boot.example");
    assert_eq!(state.runtime.claude_upstream_live.read().unwrap().as_ref().unwrap().base_url, "https://claude.example");
}

#[tokio::test]
async fn cached_budget_queries_rebind_the_employee_and_keep_policy_failures_closed() {
    use tokreef::application::access::AccessReader;
    // setup_db uses exactly one connection, so consecutive calls reuse the same statements.
    let db = setup_db().await;
    insert_test_user(&db, "u1", "E001", "one@example.com").await;
    insert_test_user(&db, "u2", "E002", "two@example.com").await;
    seed_budget(&db, "u1", 100, 80).await;
    seed_budget(&db, "u2", 200, 10).await;
    for (user, expected) in [("u1", 20), ("u2", 190), ("u1", 20)] {
        let summary = quota::service::summary(&db, user).await.unwrap();
        let (enabled, listed, snapshot) = db.decision(user, 1, "unavailable").await.unwrap();
        assert!(enabled.is_none() && !listed);
        assert_eq!(snapshot.remaining_microcents, expected);
        assert_eq!(summary.remaining_microcents, expected);
    }
    sqlx::query("DELETE FROM quota_configs WHERE id=1").execute(&db).await.unwrap();
    assert!(matches!(
        db.decision("u1", 1, "unavailable").await,
        Err(tokreef::error::AppError::PolicyUnavailable)
    ));
}
