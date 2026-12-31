//! Behavioral contracts for storage engines and the local cache adapter.
use tokreef::{
    application::{
        access::authorize,
        budget::{allocate, Actor, AllocateReq},
        ports::Stores,
    },
    config::AppConfig,
    infrastructure::{moka::local_caches, sqlite},
    user::model::CreateUserRequest,
};

fn allocation(pool: Option<&str>, node: &str, amount: i64) -> AllocateReq {
    AllocateReq {
        source_org_node_id: pool.map(str::to_owned),
        owner_id: node.to_owned(),
        owner_type: "org_node".into(),
        amount_microcents: amount,
        grant_kind: "recurring".into(),
        valid_from: None,
        valid_to: None,
        priority: 100,
        source_label: String::new(),
        category: "base".into(),
        transition: Default::default(),
    }
}

async fn concurrent_grants(stores: &Stores) -> String {
    let org = &stores.organization;
    let root = org.create_node("root", "Root", None).await.unwrap();
    let a = org.create_node("a", "A", Some(&root.id)).await.unwrap();
    let b = org.create_node("b", "B", Some(&root.id)).await.unwrap();
    let admin = stores.identity.list_admins().await.unwrap().remove(0);
    let budget = stores.budget.as_ref();
    allocate(
        budget,
        Actor::Admin(&admin.id, true),
        allocation(None, &root.id, 100),
    )
    .await
    .unwrap();
    let (first, second) = tokio::join!(
        allocate(
            budget,
            Actor::Admin(&admin.id, true),
            allocation(Some(&root.id), &a.id, 80)
        ),
        allocate(
            budget,
            Actor::Admin(&admin.id, true),
            allocation(Some(&root.id), &b.id, 80)
        )
    );
    assert_ne!(first.is_ok(), second.is_ok());
    let failure = first.err().or_else(|| second.err()).unwrap();
    assert!(matches!(failure, tokreef::error::AppError::BadRequest(_)));
    assert_eq!(budget.allocatable_from(&root.id).await.unwrap(), 20);
    root.id
}

#[tokio::test]
async fn sqlite_respects_budget_and_reopens_existing_database() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AppConfig::default();
    let keydir = dir.path().join("keys");
    tokreef::infrastructure::keyfile::FileKeys::generate(&keydir, 1).unwrap();
    let keys =
        std::sync::Arc::new(tokreef::infrastructure::keyfile::FileKeys::load(&keydir, 1).unwrap());
    cfg.database.path = dir.path().join("test.db").to_string_lossy().into_owned();
    let (pool, _, _) = sqlite::startup::initialize(&cfg, keys.as_ref(), false)
        .await
        .unwrap();
    let root = concurrent_grants(&sqlite::stores(pool.clone(), keys.clone())).await;
    pool.close().await;
    for _ in 0..2 {
        let (pool, _, _) = sqlite::startup::initialize(&cfg, keys.as_ref(), false)
            .await
            .unwrap();
        assert_eq!(
            sqlite::stores(pool.clone(), keys.clone())
                .budget
                .allocatable_from(&root)
                .await
                .unwrap(),
            20
        );
        pool.close().await;
    }
}

#[tokio::test]
async fn sqlite_access_checks_each_user_even_on_a_model_cache_hit() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AppConfig::default();
    let keydir = dir.path().join("keys");
    tokreef::infrastructure::keyfile::FileKeys::generate(&keydir, 1).unwrap();
    let keys =
        std::sync::Arc::new(tokreef::infrastructure::keyfile::FileKeys::load(&keydir, 1).unwrap());
    cfg.database.path = dir.path().join("test.db").to_string_lossy().into_owned();
    let (pool, _, _) = sqlite::startup::initialize(&cfg, keys.as_ref(), false)
        .await
        .unwrap();
    let stores = sqlite::stores(pool, keys);
    let model = stores
        .models
        .create_model(
            "test",
            None,
            None,
            100,
            200,
            "USD",
            Default::default(),
            Default::default(),
            Default::default(),
        )
        .await
        .unwrap();
    let admin = stores.identity.list_admins().await.unwrap().remove(0);
    let user = stores
        .employees
        .create_user(
            CreateUserRequest {
                employee_id: "U100".into(),
                name: "Example".into(),
                email: "member@example.com".into(),
                department: None,
                business_unit: None,
                team: None,
            },
            &admin.id,
            None,
        )
        .await
        .unwrap();
    let caches = local_caches();
    let cache = caches.model.as_ref();
    let check = || authorize(stores.access.as_ref(), &user.id, 1, "test");
    assert!(check().await.is_err());
    stores.models.enable_model(&model.id).await.unwrap();
    cache.insert("test".to_owned(), true).await;
    assert!(check().await.is_err());
    allocate(
        stores.budget.as_ref(),
        Actor::Admin(&admin.id, true),
        AllocateReq {
            owner_type: "user".into(),
            ..allocation(None, &user.id, 100)
        },
    )
    .await
    .unwrap();
    stores
        .models
        .add_user_model(Actor::Admin(&admin.id, true), &user.id, "test")
        .await
        .unwrap();
    check().await.unwrap();
    stores.models.disable_model(&model.id).await.unwrap();

    assert!(check().await.is_err());
}

#[tokio::test]
async fn embedded_engine_and_every_connection_meet_storage_requirements() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AppConfig::default();
    cfg.database.path = dir.path().join("engine.db").to_string_lossy().into_owned();
    let keydir = dir.path().join("keys");
    use tokreef::infrastructure::keyfile::FileKeys;
    FileKeys::generate(&keydir, 1).unwrap();
    let provider = FileKeys::load(&keydir, 1).unwrap();
    let (db, _, _) = sqlite::startup::initialize(&cfg, &provider, false).await.unwrap();
    // Hold each checkout until the entire pool is sampled. Repeat with
    // fresh connections to exercise the reconnect path as well.
    for _ in 0..2 {
        let mut connections = Vec::new();
        for _ in 0..db.options().get_max_connections() {
            connections.push(db.acquire().await.unwrap());
        }
        for conn in &mut connections {
            // Newly opened handles discover the file's journal mode on first access.
            let _: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_schema")
                .fetch_one(&mut **conn)
                .await
                .unwrap();
            let version: String = sqlx::query_scalar("SELECT sqlite_version()")
                .fetch_one(&mut **conn)
                .await
                .unwrap();
            let parts: Vec<u32> = version.split('.').map(|s| s.parse().unwrap()).collect();
            assert!(parts.as_slice() >= &[3, 54, 0], "{version}");
            let wal: String = sqlx::query_scalar("PRAGMA journal_mode")
                .fetch_one(&mut **conn)
                .await
                .unwrap();
            assert_eq!(wal, "wal");
            let fk: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
                .fetch_one(&mut **conn)
                .await
                .unwrap();
            assert_eq!(fk, 1);
            let schema: i64 = sqlx::query_scalar("PRAGMA user_version")
                .fetch_one(&mut **conn)
                .await
                .unwrap();
            assert_eq!(schema, 1);
            for (pragma, expected) in [
                ("PRAGMA synchronous", 2),
                ("PRAGMA busy_timeout", 5000),
                ("PRAGMA wal_autocheckpoint", 1000),
                ("PRAGMA page_size", 4096),
            ] {
                let value: i64 = sqlx::query_scalar(pragma).fetch_one(&mut **conn).await.unwrap();
                assert_eq!(value, expected, "{pragma}");
            }
        }
        for conn in connections {
            conn.close().await.unwrap();
        }
    }
}
