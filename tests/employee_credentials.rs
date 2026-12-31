use tokreef::{
    application::credentials::{Change, Credentials, KeyProtector},
    auth::service::{generate_sk, hash_sk},
    config::AppConfig,
    infrastructure::{
        keyfile::FileKeys,
        sqlite::{self, credentials::KeyDb, key_migration},
    },
    user::{model::CreateUserRequest, service},
};
use sqlx::SqlitePool;
use std::sync::Arc;

fn setup() -> (tempfile::TempDir, Arc<FileKeys>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("keys");
    FileKeys::generate(&path, 1).unwrap();
    let key = Arc::new(FileKeys::load(&path, 1).unwrap());
    (dir, key)
}
async fn fresh() -> (tempfile::TempDir, KeyDb, String) {
    let (dir, provider) = setup();
    let mut cfg = AppConfig::default();
    cfg.database.path = dir.path().join("test.db").to_string_lossy().into_owned();
    let (pool, _, _) = sqlite::startup::initialize(&cfg, provider.as_ref(), false)
        .await
        .unwrap();
    let admin: String = sqlx::query_scalar("SELECT id FROM admin_users")
        .fetch_one(&pool)
        .await
        .unwrap();
    (dir, KeyDb { pool, provider }, admin)
}
fn user() -> CreateUserRequest {
    CreateUserRequest {
        employee_id: "E1".into(),
        name: "Example".into(),
        email: "member@example.com".into(),
        business_unit: None,
        department: None,
        team: None,
    }
}

#[test]
fn envelope_authenticates_owner_record_version_and_contents() {
    let (dir, provider) = setup();
    let (clear, _, _) = generate_sk();
    let mut envelope = provider.seal("u", "id", &clear).unwrap();
    assert_ne!(
        provider.seal("u", "id", &clear).unwrap().ciphertext,
        envelope.ciphertext
    );
    assert_eq!(provider.open("u", "id", &envelope).unwrap(), clear);
    assert!(provider.open("other", "id", &envelope).is_err());
    assert!(provider.open("u", "other", &envelope).is_err());
    envelope.format += 1;
    assert!(provider.open("u", "id", &envelope).is_err());
    envelope.format = 1;
    envelope.ciphertext.truncate(60);
    assert!(provider.open("u", "id", &envelope).is_err());
    assert!(FileKeys::generate(&dir.path().join("keys"), 1).is_err());
    assert!(FileKeys::load(&dir.path().join("keys"), 2).is_err());
}

#[tokio::test]
async fn concurrent_rotation_revocation_and_reactivation() {
    let (_dir, db, admin) = fresh().await;
    let account = service::create_user(&db, user(), Some(&admin)).await.unwrap();
    let id = &account.id;
    let old = hash_sk(account.secret_key.as_ref().unwrap());
    assert_eq!(db.authenticate(&old).await.unwrap(), Some((id.clone(), 1)));
    let (a, b) = tokio::join!(
        db.change(&admin, id, 1, Change::Rotate),
        db.change(&admin, id, 1, Change::Rotate)
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let new_key = a.or(b).unwrap().secret_key.unwrap();
    assert!(db.authenticate(&old).await.unwrap().is_none());
    assert!(db.reveal(id, 1, "test").await.is_err());
    assert_eq!(db.reveal(id, 2, "test").await.unwrap(), new_key);
    assert!(db.change(&admin, id, 1, Change::Revoke).await.is_err());
    db.change(&admin, id, 2, Change::Revoke).await.unwrap();
    db.change(&admin, id, 2, Change::Revoke).await.unwrap();
    assert_eq!(db.version(id).await.unwrap(), 3);
    assert!(db.authenticate(&hash_sk(&new_key)).await.unwrap().is_none());
    db.change(&admin, id, 3, Change::Disable).await.unwrap();
    assert!(db.version(id).await.is_err());
    db.change(&admin, id, 4, Change::Enable).await.unwrap();
    assert!(!db.has_key(id).await.unwrap());
    assert_eq!(db.version(id).await.unwrap(), 5);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM secret_keys WHERE sk_ciphertext!=''")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
        0
    );
}
#[tokio::test]
async fn audit_failure_rolls_back_key_and_version() {
    let (_dir, db, admin) = fresh().await;
    let employee = service::create_user(&db, user(), Some(&admin)).await.unwrap();
    let digest = hash_sk(employee.secret_key.as_ref().unwrap());
    // Foreign key constraint prevents recording an unknown administrator.
    assert!(db
        .change("missing", &employee.id, 1, Change::Rotate)
        .await
        .is_err());
    assert_eq!(db.authenticate(&digest).await.unwrap(), Some((employee.id, 1)));
}

#[tokio::test]
async fn batch_is_bound_to_original_issue_and_expires() {
    let (_dir, db, admin) = fresh().await;
    let (out, csv) = service::import_users_from_csv(
        &db,
        &admin,
        "test.csv",
        b"employee_id,name,email\n100,Example,user@example.com\n",
    )
    .await
    .unwrap();
    let batch = &out.batch_id;
    let (id, version): (String, i64) = sqlx::query_as("SELECT id,auth_version FROM users")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    let key = db.reveal(&id, version, "test").await.unwrap();
    assert!(!csv.contains(&key));
    assert!(!service::get_batch_result(&db, batch)
        .await
        .unwrap()
        .1
        .contains(&key));
    assert!(db.download(&admin, batch).await.unwrap().contains(&key));
    assert!(db.download("wrong", batch).await.is_err());
    let second = db.change(&admin, &id, version, Change::Rotate).await.unwrap();
    let again = db.download(&admin, batch).await.unwrap();
    assert!(
        again.contains("unavailable")
            && !again.contains(&key)
            && !again.contains(second.secret_key.as_ref().unwrap())
    );
    sqlx::query("UPDATE batch_imports SET result_expires_at='2000-01-01'")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(db.download(&admin, batch).await.is_err());
}
#[tokio::test]
async fn foreign_database_is_untouched() {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::query("CREATE TABLE unrelated (value TEXT)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(sqlite::startup::initialize_schema(&pool, &Default::default())
        .await
        .is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sqlite_master WHERE type='table'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
}
#[tokio::test]
async fn rewrap_keeps_the_employee_key() {
    let (dir, db, admin) = fresh().await;
    let u = service::create_user(&db, user(), Some(&admin)).await.unwrap();
    let key = u.secret_key.unwrap();
    let path = dir.path().join("keys");
    FileKeys::generate(&path, 2).unwrap();
    let next = Arc::new(FileKeys::load(&path, 2).unwrap());
    key_migration::verify(&db.pool, next.as_ref(), true)
        .await
        .unwrap();
    assert!(key_migration::verify(&db.pool, db.provider.as_ref(), false)
        .await
        .is_err());
    let new = KeyDb {
        pool: db.pool,
        provider: next,
    };
    assert_eq!(new.reveal(&u.id, 1, "self").await.unwrap(), key);
}

struct Offline;
impl KeyProtector for Offline {
    fn version(&self) -> i64 {
        7
    }
    fn seal(
        &self,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<tokreef::application::credentials::Envelope, tokreef::error::AppError> {
        Err(tokreef::error::AppError::CredentialUnavailable)
    }
    fn open(
        &self,
        _: &str,
        _: &str,
        _: &tokreef::application::credentials::Envelope,
    ) -> Result<String, tokreef::error::AppError> {
        Err(tokreef::error::AppError::CredentialUnavailable)
    }
}

#[tokio::test]
async fn provider_failure_does_not_prevent_revocation_or_authorize_new_keys() {
    let (_dir, mut db, admin) = fresh().await;
    let employee = service::create_user(&db, user(), Some(&admin)).await.unwrap();
    let digest = hash_sk(employee.secret_key.as_ref().unwrap());
    db.provider = Arc::new(Offline);
    assert!(db.reveal(&employee.id, 1, "self").await.is_err());
    assert!(db.change(&admin, &employee.id, 1, Change::Rotate).await.is_err());
    assert_eq!(
        db.authenticate(&digest).await.unwrap(),
        Some((employee.id.clone(), 1))
    );
    db.change(&admin, &employee.id, 1, Change::Revoke).await.unwrap();
    assert!(db.authenticate(&digest).await.unwrap().is_none());
    db.pool.close().await;
    assert!(matches!(
        db.authenticate(&digest).await,
        Err(tokreef::error::AppError::CredentialUnavailable)
    ));
}

#[tokio::test]
async fn first_install_no_plaintext_and_import_does_not_store_issued_keys() {
    let (_dir, db, admin) = fresh().await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM pragma_table_info('secret_keys') WHERE name='sk_plaintext'"
        )
        .fetch_one(&db.pool)
        .await
        .unwrap(),
        0
    );
    let (batch,_)=service::import_users_from_csv(&db,&admin,"test.csv",b"employee_id,name,email\n1,First,one@example.com\n1,Duplicate,one@example.com\n2,Second,two@example.com\n").await.unwrap();
    let rendered = db.download(&admin, &batch.batch_id).await.unwrap();
    let mut reader = csv::Reader::from_reader(rendered.as_bytes());
    let records: Vec<_> = reader.records().map(Result::unwrap).collect();
    assert_eq!(records.len(), 3);
    assert!(records[1][7].is_empty());
    let stored: (String, String) =
        sqlx::query_as("SELECT result_csv,issued_key_refs FROM batch_imports WHERE id=?")
            .bind(&batch.batch_id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    for i in [0, 2] {
        let key = &records[i][7];
        assert!(key.starts_with("sk-tr-"));
        assert!(!stored.0.contains(key) && !stored.1.contains(key));
        let (id, _) = db.authenticate(&hash_sk(key)).await.unwrap().unwrap();
        let employee: String = sqlx::query_scalar("SELECT employee_id FROM users WHERE id=?")
            .bind(id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(employee.as_str(), &records[i][0]);
    }
}

use tokreef::application::{
    access::authorize,
    budget::{allocate, Actor, AllocateReq, Opening, Transition},
};
use tokreef::error::AppError;

fn grant(source: Option<&str>, user: &str, amount: i64, transition: Transition) -> AllocateReq {
    AllocateReq {
        source_org_node_id: source.map(str::to_owned),
        owner_type: "user".into(),
        owner_id: user.into(),
        amount_microcents: amount,
        grant_kind: "recurring".into(),
        valid_from: None,
        valid_to: None,
        priority: 100,
        source_label: String::new(),
        category: "base".into(),
        transition,
    }
}

#[tokio::test]
async fn scheduled_handover_reserves_capacity_and_restores_direct_budget_on_cancel() {
    let (_dir, db, admin) = fresh().await;
    let stores = sqlite::stores(db.pool.clone(), db.provider.clone());
    let actor = || Actor::Admin(&admin, true);
    let budget = stores.budget.as_ref();
    let id = stores
        .employees
        .create_user(user(), &admin, None)
        .await
        .unwrap()
        .id;
    let node = stores
        .organization
        .create_node("eng", "Engineering", None)
        .await
        .unwrap()
        .id;
    let org = |amount, kind| grant(Some(&node), &id, amount, kind);
    allocate(
        budget,
        actor(),
        AllocateReq {
            owner_type: "org_node".into(),
            ..grant(None, &node, 150, Transition::Standard)
        },
    )
    .await
    .unwrap();
    allocate(budget, actor(), grant(None, &id, 100, Transition::Standard))
        .await
        .unwrap();
    sqlite::grant_service::deduct_from_user(&db.pool, &id, 80)
        .await
        .unwrap();
    assert!(allocate(budget, actor(), org(120, Transition::NextPeriod))
        .await
        .is_err());
    stores.organization.add_membership(&id, &node).await.unwrap();
    assert!(allocate(budget, actor(), org(120, Transition::Standard))
        .await
        .is_err());
    assert!(allocate(budget, Actor::Manager(&id), org(120, Transition::Stack))
        .await
        .is_err());
    assert!(allocate(budget, actor(), org(151, Transition::NextPeriod))
        .await
        .is_err());
    let scheduled = allocate(budget, actor(), org(120, Transition::NextPeriod))
        .await
        .unwrap();
    assert_eq!(budget.allocatable_from(&node).await.unwrap(), 30);
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 20);
    assert!(budget.transfer_user_org(&admin, &id, &node, None).await.is_err());
    assert!(allocate(budget, actor(), org(10, Transition::Standard))
        .await
        .is_err());
    let direct = allocate(budget, actor(), org(0, Transition::Cancel))
        .await
        .unwrap();
    assert_eq!(direct.valid_to, None);
    assert_eq!(direct.used_microcents, 80);
    assert_eq!(budget.allocatable_from(&node).await.unwrap(), 150);
    assert!(scheduled.valid_from.is_some());
    let next = allocate(budget, actor(), org(120, Transition::NextPeriod))
        .await
        .unwrap();
    let boundary = next.valid_from.unwrap();
    let old = sqlite::grant_repository::get_grant(&db.pool, &direct.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(old.valid_to.as_ref(), Some(&boundary));
    assert!(!old.effective(&boundary));
    sqlx::query("UPDATE quota_grant SET valid_to='2001-01-01T00:00:00' WHERE id=?")
        .bind(old.id)
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE quota_grant SET valid_from='2001-01-01T00:00:00' WHERE id=?")
        .bind(next.id)
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 120);
    assert!(allocate(budget, actor(), org(0, Transition::Cancel))
        .await
        .is_err());
}

#[tokio::test]
async fn quick_setup_is_atomic_and_never_inherits_future_models() {
    let (_dir, db, admin) = fresh().await;
    let stores = sqlite::stores(db.pool.clone(), db.provider.clone());
    let model = stores
        .models
        .create_model(
            "one",
            None,
            None,
            1,
            2,
            "USD",
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .await
        .unwrap();
    let opening = Opening {
        amount_microcents: 100,
        models: vec!["one".into()],
    };
    assert!(stores
        .employees
        .create_user(user(), &admin, Some(&opening))
        .await
        .is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM secret_keys")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
        0
    );
    stores.models.enable_model(&model.id).await.unwrap();
    let id = stores
        .employees
        .create_user(user(), &admin, Some(&opening))
        .await
        .unwrap()
        .id;
    let check = || authorize(stores.access.as_ref(), &id, 1, "one");
    check().await.unwrap();
    let later = stores
        .models
        .create_model(
            "later",
            None,
            None,
            1,
            2,
            "USD",
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .await
        .unwrap();
    stores.models.enable_model(&later.id).await.unwrap();
    assert!(matches!(
        authorize(stores.access.as_ref(), &id, 1, "later").await,
        Err(AppError::NotFound(_))
    ));
    let actor = || Actor::Admin(&admin, true);
    let budget = stores.budget.as_ref();
    budget
        .update_global_config(&admin, 200, 1, 7.0, "USD")
        .await
        .unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 100);
    sqlite::grant_service::deduct_from_user(&db.pool, &id, 80)
        .await
        .unwrap();
    allocate(budget, actor(), grant(None, &id, 150, Transition::Standard))
        .await
        .unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 70);
    allocate(budget, actor(), grant(None, &id, 50, Transition::Standard))
        .await
        .unwrap();
    assert!(matches!(check().await, Err(AppError::QuotaExceeded { .. })));
    let top = AllocateReq {
        category: "topup".into(),
        grant_kind: "one_time".into(),
        valid_to: Some("2099-01-01T00:00:00".into()),
        ..grant(None, &id, 25, Transition::Standard)
    };
    let top = allocate(budget, actor(), top).await.unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 25);
    sqlx::query("UPDATE quota_grant SET valid_to='2001-01-01T00:00:00' WHERE id=?")
        .bind(&top.id)
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 0);
    sqlx::query("UPDATE quota_grant SET current_period_start='2001-01-01T00:00:00' WHERE category='base'")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 50);
    check().await.unwrap();
    stores
        .models
        .remove_user_model(actor(), &id, "one")
        .await
        .unwrap();
    assert!(matches!(check().await, Err(AppError::NotFound(_))));
    stores.models.add_user_model(actor(), &id, "one").await.unwrap();
    sqlx::query("DROP TABLE admin_audit_log")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(stores
        .models
        .remove_user_model(actor(), &id, "one")
        .await
        .is_err());
    assert!(
        allocate(budget, actor(), grant(None, &id, 0, Transition::Standard))
            .await
            .is_err()
    );
    check().await.unwrap();
    sqlx::query("DROP TABLE user_model_access")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(check().await, Err(AppError::PolicyUnavailable)));
}

#[tokio::test]
async fn combined_sources_require_confirmation_and_obey_manager_scope() {
    let (_dir, db, admin) = fresh().await;
    let stores = sqlite::stores(db.pool.clone(), db.provider.clone());
    let budget = stores.budget.as_ref();
    let actor = || Actor::Admin(&admin, true);
    let id = stores
        .employees
        .create_user(user(), &admin, None)
        .await
        .unwrap()
        .id;
    let manager = stores
        .employees
        .create_user(
            CreateUserRequest {
                employee_id: "M100".into(),
                email: "lead@example.com".into(),
                ..user()
            },
            &admin,
            None,
        )
        .await
        .unwrap()
        .id;
    let org = &stores.organization;
    let dept = org.create_node("eng", "Engineering", None).await.unwrap().id;
    let other = org.create_node("ops", "Operations", None).await.unwrap().id;
    org.add_membership(&id, &dept).await.unwrap();
    org.add_membership(&id, &other).await.unwrap();
    org.add_manager(&dept, &manager).await.unwrap();
    for node in [&dept, &other] {
        allocate(
            budget,
            actor(),
            AllocateReq {
                owner_type: "org_node".into(),
                ..grant(None, node, 200, Transition::Standard)
            },
        )
        .await
        .unwrap();
    }
    let model = stores
        .models
        .create_model(
            "allowed",
            None,
            None,
            1,
            2,
            "USD",
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .await
        .unwrap();
    stores.models.enable_model(&model.id).await.unwrap();
    stores
        .models
        .add_user_model(Actor::Manager(&manager), &id, "allowed")
        .await
        .unwrap();
    let check = || authorize(stores.access.as_ref(), &id, 1, "allowed");
    assert!(matches!(check().await, Err(AppError::QuotaExceeded { .. })));
    allocate(budget, actor(), grant(None, &id, 100, Transition::Standard))
        .await
        .unwrap();
    let amount = |n| grant(Some(&dept), &id, n, Transition::Standard);
    assert!(matches!(
        allocate(budget, Actor::Manager(&manager), amount(20)).await,
        Err(AppError::Conflict(_))
    ));
    assert!(matches!(
        allocate(
            budget,
            Actor::Manager(&manager),
            grant(Some(&other), &id, 20, Transition::Standard)
        )
        .await,
        Err(AppError::Forbidden(_))
    ));
    allocate(
        budget,
        actor(),
        AllocateReq {
            transition: Transition::Stack,
            ..amount(20)
        },
    )
    .await
    .unwrap();
    allocate(budget, Actor::Manager(&manager), amount(30))
        .await
        .unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 130);
    check().await.unwrap();
    org.remove_manager(&dept, &manager).await.unwrap();
    assert!(matches!(
        stores
            .models
            .remove_user_model(Actor::Manager(&manager), &id, "allowed")
            .await,
        Err(AppError::Forbidden(_))
    ));
    budget.transfer_user_org(&admin, &id, &dept, None).await.unwrap();
    assert_eq!(budget.user_remaining(&id).await.unwrap(), 100);
    assert_eq!(budget.allocatable_from(&dept).await.unwrap(), 200);
}

#[tokio::test]
async fn reporting_and_settlement_agree_for_every_reset_day() {
    let (_dir, db, admin) = fresh().await;
    let stores = sqlite::stores(db.pool.clone(), db.provider.clone());
    let id = stores
        .employees
        .create_user(user(), &admin, None)
        .await
        .unwrap()
        .id;
    for day in 1..=28 {
        stores
            .budget
            .update_global_config(&admin, 100, day, 7.0, "USD")
            .await
            .unwrap();
        assert_eq!(
            stores.budget.summary(&id).await.unwrap().period_start,
            sqlite::quota_service::period(day)
        );
    }
    sqlx::query("DROP INDEX unq_grant_direct_base")
        .execute(&db.pool)
        .await
        .unwrap();
    let error = sqlite::startup::initialize_schema(&db.pool, &Default::default())
        .await
        .unwrap_err();
    assert!(error.to_string().contains("unq_grant_direct_base"));
    let mut conn = db.pool.acquire().await.unwrap();
    let drift = sqlite::migrate::compare(&mut conn, sqlite::migrate::latest())
        .await
        .unwrap();
    assert_eq!(drift.missing, ["unq_grant_direct_base"]);
    drop(conn);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM users")
            .fetch_one(&db.pool)
            .await
            .unwrap(),
        1
    );
}

#[tokio::test]
async fn repeated_digest_lookups_do_not_share_identities_or_revocations() {
    let (_dir, db, admin) = fresh().await;
    let first = service::create_user(&db, user(), Some(&admin)).await.unwrap();
    let second = service::create_user(
        &db,
        CreateUserRequest {
            employee_id: "E2".into(),
            email: "other@example.com".into(),
            ..user()
        },
        Some(&admin),
    )
    .await
    .unwrap();
    let one = hash_sk(first.secret_key.as_deref().unwrap());
    let two = hash_sk(second.secret_key.as_deref().unwrap());
    for _ in 0..4 {
        assert_eq!(db.authenticate(&one).await.unwrap(), Some((first.id.clone(), 1)));
        assert_eq!(db.authenticate(&two).await.unwrap(), Some((second.id.clone(), 1)));
        assert!(db.authenticate(&hash_sk("unknown")).await.unwrap().is_none());
    }
    db.change(&admin, &first.id, 1, Change::Disable).await.unwrap();
    assert!(db.authenticate(&one).await.unwrap().is_none());
    assert_eq!(db.authenticate(&two).await.unwrap(), Some((second.id, 1)));
}

#[test]
fn master_key_paths_respect_tokreef_defaults_and_overrides() {
    let home = tempfile::tempdir().unwrap();
    let mut init = std::process::Command::new(env!("CARGO_BIN_EXE_tokreef"));
    init.current_dir(home.path())
        .env_clear()
        .env("HOME", home.path())
        .arg("init-master-key");
    assert!(init.status().unwrap().success());
    let default = home.path().join(".config/tokreef/keys/v1.key");
    let original = std::fs::read(&default).unwrap();
    assert_eq!(original.len(), 32);

    let custom = home.path().join("custom");
    init.env("TOKREEF_KEY_DIR", &custom).env("TOKREEF_KEY_VERSION", "2");
    assert!(init.status().unwrap().success());
    assert_eq!(std::fs::metadata(custom.join("v2.key")).unwrap().len(), 32);
    assert_eq!(std::fs::read(default).unwrap(), original);
}
