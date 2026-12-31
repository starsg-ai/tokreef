use tokreef::{
    application::{
        gateway::GatewayStore,
        intents::{Dispatch, Filter, IntentStore},
        settlement::{Commit, UsageEntry},
    },
    config::AppConfig,
    domains::billing::TokenUsage,
    error::AppError,
    infrastructure::sqlite::{billing_repository, migrate, startup},
};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};

async fn open(path: &str) -> SqlitePool {
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(SqliteConnectOptions::new().filename(path).create_if_missing(true))
        .await
        .unwrap()
}
async fn setup(path: &str) -> SqlitePool {
    let db = open(path).await;
    startup::initialize_schema(&db, &AppConfig::default().quota)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO quota_grant
        (id,owner_type,owner_id,amount_microcents,grant_kind,valid_to,priority,category,created_at,updated_at)
        VALUES ('first','user','u',40,'one_time','2099-01-01',10,'topup','2026-01-01','2026-01-01'),
               ('last','user','u',60,'one_time','2099-01-01',20,'topup','2026-01-01','2026-01-01')",
    )
    .execute(&db)
    .await
    .unwrap();
    db
}
fn entry(id: &str) -> UsageEntry<'_> {
    UsageEntry {
        owner_id: "instance",
        user_id: "u",
        model_name: "model",
        request_id: id,
        usage: TokenUsage {
            input_tokens: 7,
            ..Default::default()
        },
        cost: 770,
        currency: "CNY",
        due: 110,
        review: None,
        latency_ms: 4,
        status_code: 200,
        error_message: None,
    }
}
fn dispatch(id: &str) -> Dispatch {
    Dispatch {
        request_id: id.into(),
        owner_id: "instance".into(),
        user_id: "u".into(),
        model: "model".into(),
        upstream_model: "model".into(),
        operation: "chat".into(),
        streaming: false,
        route: "route".into(),
    }
}
async fn register(db: &SqlitePool, id: &str) {
    db.register(&[dispatch(id)]).await.unwrap();
}
async fn totals(db: &SqlitePool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT count(*),coalesce(sum(debited_usd_microcents),0),
        (SELECT sum(used_microcents) FROM quota_grant) FROM usage_records",
    )
    .fetch_one(db)
    .await
    .unwrap()
}
#[tokio::test]
async fn concurrent_delivery_and_replay_after_restart_charge_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.db");
    let path = path.to_str().unwrap();
    let a = setup(path).await;
    let b = open(path).await;
    register(&a, "shared").await;
    let item = entry("shared");
    let (one, two) = tokio::join!(a.commit_usage(&item), b.commit_usage(&item));
    let results = [one.unwrap(), two.unwrap()];
    assert!(results.iter().any(|r| matches!(r, Commit::Duplicate)));
    assert!(results.iter().any(|r| matches!(
        r,
        Commit::Applied {
            overage: 10,
            review: None
        }
    )));
    a.close().await;
    b.close().await;
    let db = open(path).await;
    assert!(matches!(db.commit_usage(&item).await.unwrap(), Commit::Duplicate));
    let mut conflict = entry("shared");
    conflict.user_id = "another";
    assert!(matches!(
        db.commit_usage(&conflict).await,
        Err(AppError::Conflict(_))
    ));
    conflict.user_id = "u";
    conflict.usage.input_tokens += 1;
    assert!(matches!(
        db.commit_usage(&conflict).await,
        Err(AppError::Conflict(_))
    ));
    assert_eq!(totals(&db).await, (1, 110, 110));
    let parts: Vec<i64> = sqlx::query_scalar("SELECT used_microcents FROM quota_grant ORDER BY priority")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(parts, [40, 70]);
    register(&db, "exhausted").await;
    assert!(matches!(
        db.commit_usage(&entry("exhausted")).await.unwrap(),
        Commit::Applied {
            overage: 110,
            review: None
        }
    ));
    assert_eq!(totals(&db).await, (2, 220, 220));
}

#[tokio::test]
async fn partial_write_or_ignored_update_rolls_back_entire_charge() {
    let db = setup(":memory:").await;
    register(&db, "attempt").await;
    for injection in [
        "CREATE TRIGGER fail AFTER UPDATE ON quota_grant WHEN NEW.id='first' BEGIN SELECT RAISE(ABORT,'first'); END",
        "CREATE TRIGGER fail BEFORE UPDATE ON quota_grant WHEN NEW.id='last' BEGIN SELECT RAISE(IGNORE); END",
        "CREATE TRIGGER fail AFTER UPDATE ON quota_grant WHEN NEW.id='last' BEGIN SELECT RAISE(ABORT,'last'); END",
        "CREATE TRIGGER fail BEFORE INSERT ON usage_records BEGIN SELECT RAISE(IGNORE); END",
        "CREATE TRIGGER fail AFTER INSERT ON usage_records BEGIN SELECT RAISE(ABORT,'insert'); END",
    ] {
        sqlx::raw_sql(injection)
            .execute(&db)
            .await
            .unwrap();
        assert!(db.commit_usage(&entry("attempt")).await.is_err());
        assert_eq!(totals(&db).await, (0, 0, 0));
        sqlx::query("DROP TRIGGER fail").execute(&db).await.unwrap();
    }
    db.commit_usage(&entry("attempt")).await.unwrap();
    assert_eq!(totals(&db).await, (1, 110, 110));
}
#[tokio::test]
async fn unavailable_grants_and_unknown_usage_are_not_free() {
    let db = setup(":memory:").await;
    sqlx::query("UPDATE quota_grant SET status='frozen' WHERE id='first'")
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("UPDATE quota_grant SET valid_to='2000-01-01' WHERE id='last'")
        .execute(&db)
        .await
        .unwrap();
    register(&db, "expired").await;
    assert!(matches!(
        db.commit_usage(&entry("expired")).await.unwrap(),
        Commit::Applied {
            overage: 0,
            review: Some("no_grant")
        }
    ));
    for reason in [None, Some("missing_price"), Some("missing_usage")] {
        let mut item = entry(reason.unwrap_or("free"));
        item.cost = 0;
        item.due = 0;
        item.review = reason;
        register(&db, item.request_id).await;
        db.commit_usage(&item).await.unwrap();
    }
    assert_eq!(totals(&db).await, (4, 0, 0));
    let query = serde_json::from_str(r#"{"settlement_status":"review"}"#).unwrap();
    let (records, count) = billing_repository::list_usage_records(&db, &query).await.unwrap();
    assert_eq!(count, 3);
    assert_eq!(records.iter().map(|r| r.due_usd_microcents).sum::<i64>(), 110);
    assert!(records.iter().all(|r| r.settlement_status == "review"));
    assert!(serde_json::to_value(&records[0])
        .unwrap()
        .get("settlement_reason")
        .is_none());
    let invalid = serde_json::from_str(r#"{"settlement_status":"bogus"}"#).unwrap();
    assert!(matches!(
        billing_repository::list_usage_records(&db, &invalid).await,
        Err(AppError::BadRequest(_))
    ));
}
#[tokio::test]
async fn baseline_keeps_unique_request_ids_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("baseline.db");
    let path = file.to_str().unwrap();
    let db = setup(path).await;
    register(&db, "original").await;
    db.commit_usage(&entry("original")).await.unwrap();
    db.close().await;
    migrate::upgrade(path).await.unwrap();
    let db = open(path).await;
    startup::initialize_schema(&db, &AppConfig::default().quota).await.unwrap();
    assert!(matches!(db.commit_usage(&entry("original")).await.unwrap(), Commit::Duplicate));
    assert_eq!(totals(&db).await, (1, 110, 110));
}

#[tokio::test]
async fn failed_commit_and_rollover_do_not_leak_a_partial_reset() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("commit.db");
    let db = setup(file.to_str().unwrap()).await;
    register(&db, "roll").await;
    sqlx::raw_sql(
        "UPDATE quota_grant SET category='base',grant_kind='recurring',
        current_period_start='2001-01-01T00:00:00',used_microcents=10 WHERE id='first';
        CREATE TRIGGER deferred_failure AFTER INSERT ON usage_records BEGIN
        INSERT INTO user_model_access (id,user_id,model,created_at) VALUES ('test','missing','m','now');
        END;
        PRAGMA defer_foreign_keys=ON;",
    )
    .execute(&db)
    .await
    .unwrap();
    assert!(db.commit_usage(&entry("roll")).await.is_err());
    assert_eq!(totals(&db).await, (0, 0, 10));
    sqlx::query("DROP TRIGGER deferred_failure")
        .execute(&db)
        .await
        .unwrap();
    db.commit_usage(&entry("roll")).await.unwrap();
    assert_eq!(totals(&db).await, (1, 110, 110));
}

#[tokio::test]
async fn registrations_are_atomic_and_duplicates_cannot_be_sent_again() {
    let db = setup(":memory:").await;
    assert!(db
        .register(&[dispatch("first"), dispatch("first")])
        .await
        .is_err());
    assert!(db.commit_usage(&entry("first")).await.is_err());
    db.register(&[dispatch("first"), dispatch("second")])
        .await
        .unwrap();
    db.commit_usage(&entry("first")).await.unwrap();
    assert!(db
        .register(&[dispatch("third"), dispatch("first")])
        .await
        .is_err());
    assert!(db.commit_usage(&entry("third")).await.is_err());
    assert!(db.cancel_unsent("second", "other").await.is_err());
    db.cancel_unsent("second", "instance").await.unwrap();
    assert_eq!(totals(&db).await, (1, 110, 110));
}

#[tokio::test]
async fn recovery_respects_live_owners_and_exactly_one_sweeper_claims_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sweep.db");
    let a = setup(path.to_str().unwrap()).await;
    let b = open(path.to_str().unwrap()).await;
    a.register(&[dispatch("live"), dispatch("stale")]).await.unwrap();
    let now = tokreef::application::intents::now();
    a.maintain("instance", &["live".into()], now + 70_000)
        .await
        .unwrap();
    b.maintain("other", &["stale".into()], now + 70_000)
        .await
        .unwrap();
    let (x, y) = tokio::join!(
        a.maintain("instance", &[], now + 121_000),
        b.maintain("other", &[], now + 121_000)
    );
    assert_eq!(x.unwrap() + y.unwrap(), 1);
    let (rows, n) = b.receipts(Filter::default()).await.unwrap();
    assert_eq!(n, 1);
    assert_eq!(rows[0].request_id, "stale");
    assert_eq!(rows[0].reason, "expired");
    let mut wrong = entry("stale");
    wrong.owner_id = "other";
    assert!(b.commit_usage(&wrong).await.is_err());
    assert_eq!(totals(&a).await, (0, 0, 0));
    a.commit_usage(&entry("stale")).await.unwrap();
    assert_eq!(b.receipts(Filter::default()).await.unwrap().1, 0);
    assert_eq!(totals(&a).await, (1, 110, 110));
}

#[tokio::test]
async fn confirmed_unbilled_requires_atomic_audit_and_blocks_late_debit() {
    let db = setup(":memory:").await;
    register(&db, "pending").await;
    assert!(db.close_unbilled("pending", "root", "case-1").await.is_err());
    db.flag("pending", "instance", "timeout", "req_sample")
        .await
        .unwrap();
    assert!(db.close_unbilled("pending", "missing", "case-1").await.is_err());
    assert_eq!(db.receipts(Filter::default()).await.unwrap().1, 1);
    sqlx::query("INSERT INTO admin_users(id,username,password_hash,display_name,role) VALUES ('root','root','unused','test','super_admin')").execute(&db).await.unwrap();
    assert!(db.close_unbilled("pending", "root", "").await.is_err());
    db.close_unbilled("pending", "root", "case-1").await.unwrap();
    assert!(db.close_unbilled("pending", "root", "case-1").await.is_err());
    assert!(db.commit_usage(&entry("pending")).await.is_err());
    assert_eq!(totals(&db).await, (0, 0, 0));
    let audit:i64=sqlx::query_scalar("SELECT count(*) FROM admin_audit_log WHERE target_id='pending' AND action='settlement.close_unbilled'").fetch_one(&db).await.unwrap();
    assert_eq!(audit, 1);
}

#[tokio::test]
async fn stale_receipts_do_not_charge_a_new_period() {
    let db = setup(":memory:").await;
    register(&db, "past").await;
    sqlx::query("UPDATE settlement_intents SET gmt_create=1,lease_until_ms=2")
        .execute(&db)
        .await
        .unwrap();
    assert_eq!(db.maintain("new", &[], 3).await.unwrap(), 1);
    assert!(db.commit_usage(&entry("past")).await.is_err());
    assert_eq!(totals(&db).await, (0, 0, 0));
    assert_eq!(db.receipts(Filter::default()).await.unwrap().1, 1);
}

#[test]
fn receipt_access_is_read_only_for_auditors() {
    use tokreef::auth::middleware::role_allows;
    use axum::http::Method;
    let path = "/admin/v1/settlement-intents";
    for role in ["auditor", "admin", "super_admin"] {
        assert!(role_allows(role, &Method::GET, path));
        assert_eq!(
            role_allows(role, &Method::POST, &format!("{path}/id/close")),
            role == "super_admin"
        );
    }
    assert!(!role_allows("user", &Method::GET, path));
}
