//! Startup checks, upgrades and diagnosis against real database files.
use tokreef::{
    application::credentials::KeyProtector,
    auth::service::{generate_sk, hash_sk},
    config::AppConfig,
    infrastructure::{
        keyfile::FileKeys,
        sqlite::{
            doctor, key_migration,
            migrate::{self, State},
            startup,
        },
    },
};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    SqlitePool,
};

struct Fixture {
    dir: tempfile::TempDir,
    path: String,
    keys: FileKeys,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        FileKeys::generate(&dir.path().join("keys"), 1).unwrap();
        let keys = FileKeys::load(&dir.path().join("keys"), 1).unwrap();
        let path = dir.path().join("test.db").to_string_lossy().into_owned();
        Self { dir, path, keys }
    }
    async fn open(&self) -> SqlitePool {
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename(&self.path)
                    .create_if_missing(true),
            )
            .await
            .unwrap()
    }
    async fn start(&self) -> anyhow::Result<SqlitePool> {
        let mut cfg = AppConfig::default();
        cfg.database.path = self.path.clone();
        Ok(startup::initialize(&cfg, &self.keys, false).await?.0)
    }
    async fn examine(&self) -> doctor::Report {
        doctor::examine(&self.path, Ok(&self.keys as &dyn KeyProtector))
            .await
            .unwrap()
    }
}
async fn run(db: &SqlitePool, sql: &'static str) {
    sqlx::raw_sql(sql).execute(db).await.unwrap();
}
async fn data_version(conn: &mut sqlx::SqliteConnection) -> i64 {
    sqlx::query_scalar("PRAGMA data_version")
        .fetch_one(conn)
        .await
        .unwrap()
}
async fn employee(db: &SqlitePool, keys: &FileKeys, id: &str) -> String {
    let (clear, digest, prefix) = generate_sk();
    let sealed = keys.seal(id, id, &clear).unwrap();
    sqlx::query("INSERT INTO users(id,employee_id,email,name) VALUES(?1,?1,?1,?1)")
        .bind(id)
        .execute(db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO secret_keys(id,user_id,sk_hash,sk_prefix,sk_ciphertext,key_version,format_version) VALUES(?1,?1,?2,?3,?4,?5,?6)")
        .bind(id).bind(&digest).bind(prefix).bind(sealed.ciphertext).bind(sealed.version).bind(sealed.format)
        .execute(db).await.unwrap();
    clear
}

#[tokio::test]
async fn fresh_install_records_versions_and_restarts() {
    let fixture = Fixture::new();
    fixture.start().await.unwrap().close().await;
    let db = fixture.start().await.unwrap();
    let versions: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(versions, [1]);
    let mut conn = db.acquire().await.unwrap();
    assert_eq!(migrate::inspect(&mut conn).await.unwrap(), State::Current);
}

#[tokio::test]
async fn operator_and_backup_objects_do_not_block_startup() {
    let fixture = Fixture::new();
    let db = fixture.start().await.unwrap();
    run(
        &db,
        "CREATE INDEX my_index ON usage_records(status_code);
         CREATE VIEW my_report AS SELECT * FROM users;
         CREATE TABLE _litestream_seq (id INTEGER PRIMARY KEY, seq INTEGER);
         CREATE TABLE _litestream_lock (id INTEGER);",
    )
    .await;
    db.close().await;
    fixture.start().await.unwrap().close().await;
    let report = fixture.examine().await;
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert!(report.notes.iter().any(|n| n.ends_with("my_index")));
}

#[tokio::test]
async fn current_baseline_is_idempotent_and_unrecorded_schemas_are_refused() {
    let fixture = Fixture::new();
    let db = fixture.start().await.unwrap();
    for _ in 0..2 {
        let done = migrate::upgrade(&fixture.path).await.unwrap();
        assert_eq!((done.from, done.to), (1, 1));
    }
    run(&db, "DROP TABLE _sqlx_migrations; PRAGMA user_version=4").await;
    db.close().await;
    assert!(fixture.start().await.is_err());
    assert!(migrate::upgrade(&fixture.path).await.is_err());
    let db = fixture.open().await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name='_sqlx_migrations'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn unsafe_databases_are_refused_with_a_reason() {
    for (sql, reason) in [
        (
            "INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time) VALUES(99,'future',1,x'00',0)",
            "newer than this program",
        ),
        (
            "UPDATE _sqlx_migrations SET checksum=x'00' WHERE version=1",
            "Migration 1 recorded in the database does not match",
        ),
        (
            "UPDATE _sqlx_migrations SET success=0 WHERE version=1",
            "Migration 1 did not finish",
        ),
        (
            "UPDATE _sqlx_migrations SET checksum=x'00' WHERE version=1;
             INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time) VALUES(4,'future',1,x'00',0)",
            "newer than this program",
        ),
        ("DELETE FROM _sqlx_migrations", "not created by TokReef"),
    ] {
        let fixture = Fixture::new();
        let db = fixture.start().await.unwrap();
        run(&db, sql).await;
        db.close().await;
        let error = fixture.start().await.unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
        assert!(migrate::upgrade(&fixture.path).await.is_err());
        assert!(!fixture.examine().await.problems.is_empty());
    }
}

#[tokio::test]
async fn another_applications_database_is_left_alone() {
    let fixture = Fixture::new();
    let db = fixture.open().await;
    run(&db, "CREATE TABLE theirs (id INTEGER); PRAGMA user_version=4;").await;
    db.close().await;
    assert!(fixture.start().await.is_err());
    let error = migrate::upgrade(&fixture.path).await.unwrap_err().to_string();
    assert!(error.contains("not created by TokReef"), "{error}");
    let db = fixture.open().await;
    let names: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_master")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(names, ["theirs"]);
}

#[tokio::test]
async fn one_damaged_key_is_reported_but_a_wrong_master_key_stops_startup() {
    let fixture = Fixture::new();
    let db = fixture.start().await.unwrap();
    let good = employee(&db, &fixture.keys, "good").await;
    employee(&db, &fixture.keys, "bad").await;
    run(&db, "UPDATE secret_keys SET sk_ciphertext='00' WHERE id='bad'").await;
    let audit = key_migration::verify(&db, &fixture.keys, false).await.unwrap();
    assert_eq!((audit.checked, audit.problems.len()), (2, 1));
    assert!(audit.problems[0].starts_with("bad:"));
    assert!(key_migration::verify(&db, &fixture.keys, true).await.is_err());
    db.close().await;

    let db = fixture.start().await.unwrap();
    let known: i64 = sqlx::query_scalar("SELECT count(*) FROM secret_keys WHERE sk_hash=?")
        .bind(hash_sk(&good))
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(known, 1);
    db.close().await;
    let report = fixture.examine().await;
    assert_eq!(report.problems.len(), 1);
    assert!(!format!("{report:?}").contains(&good));

    let other = fixture.dir.path().join("other-keys");
    FileKeys::generate(&other, 1).unwrap();
    let wrong = FileKeys::load(&other, 1).unwrap();
    let mut cfg = AppConfig::default();
    cfg.database.path = fixture.path.clone();
    let error = startup::initialize(&cfg, &wrong, false).await.unwrap_err();
    assert!(error.to_string().contains("Restore the original key directory"));
}

#[tokio::test]
async fn doctor_changes_nothing_while_the_gateway_is_running() {
    let fixture = Fixture::new();
    let db = fixture.start().await.unwrap();
    employee(&db, &fixture.keys, "e1").await;
    run(&db, "DROP INDEX unq_grant_direct_base").await;
    // This changes when any other connection commits, so stay on one connection.
    let mut conn = db.acquire().await.unwrap();
    let before = data_version(&mut conn).await;
    let report = fixture.examine().await;
    assert_eq!(report.problems, ["missing schema object: unq_grant_direct_base"]);
    assert_eq!(data_version(&mut conn).await, before);
}

#[tokio::test]
async fn required_tables_and_unique_indexes_block_startup_even_with_current_history() {
    for (damage, name) in [
        ("DROP TABLE settlement_intents", "settlement_intents"),
        ("DROP INDEX unq_ur_request_id", "unq_ur_request_id"),
        (
            "DROP INDEX unq_si_request; CREATE INDEX unq_si_request ON settlement_intents(request_id)",
            "unq_si_request",
        ),
        ("DROP INDEX unq_grant_direct_base", "unq_grant_direct_base"),
        ("DROP INDEX idx_sk_hash", "idx_sk_hash"),
    ] {
        let fixture = Fixture::new();
        let db = fixture.start().await.unwrap();
        run(&db, damage).await;
        db.close().await;
        let err = fixture.start().await.unwrap_err().to_string();
        assert!(err.contains(name), "{err}");
        assert!(migrate::upgrade(&fixture.path)
            .await
            .unwrap_err()
            .to_string()
            .contains(name));
        assert!(fixture.examine().await.problems.iter().any(|s| s.contains(name)));
    }
}

#[tokio::test]
async fn missing_lookup_index_is_reported_without_blocking_service() {
    let fixture = Fixture::new();
    let db = fixture.start().await.unwrap();
    run(&db, "DROP INDEX idx_ur_user_time").await;
    migrate::upgrade(&fixture.path).await.unwrap();
    db.close().await;
    fixture.start().await.unwrap().close().await;
    assert_eq!(
        fixture.examine().await.problems,
        ["missing schema object: idx_ur_user_time"]
    );
}
