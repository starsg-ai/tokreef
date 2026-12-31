//! Versioned schema changes. The database records what has been applied, and
//! startup compares that record with the migrations built into the program.
//!
//! Released files are immutable. Add a new numbered file for every change.
use sqlx::{sqlite::SqliteConnectOptions, AssertSqlSafe, Connection, SqlSafeStr, SqliteConnection};
use sqlx_core::migrate::{Migration, MigrationType, Migrator};
use std::{collections::BTreeMap, sync::OnceLock};

const FILES: &[(i64, &str, &str)] = &[(
    1,
    "initial",
    include_str!("../../../migrations/sqlite/0001_initial.sql"),
)];
const HISTORY: &str = "_sqlx_migrations";

fn migrator() -> &'static Migrator {
    static MIGRATOR: OnceLock<Migrator> = OnceLock::new();
    MIGRATOR.get_or_init(|| {
        Migrator::with_migrations(
            FILES
                .iter()
                .map(|(version, name, sql)| {
                    // A checkout with CRLF line endings must produce the same checksum.
                    let sql = AssertSqlSafe(sql.replace("\r\n", "\n")).into_sql_str();
                    Migration::new(*version, (*name).into(), MigrationType::Simple, sql, false)
                })
                .collect(),
        )
    })
}

pub fn latest() -> i64 {
    FILES[FILES.len() - 1].0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Empty,
    Current,
    Behind { applied: i64 },
}

impl std::fmt::Display for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            State::Empty => write!(f, "The database is empty."),
            State::Current => write!(f, "Database schema version {}.", latest()),
            State::Behind { applied } => write!(
                f,
                "Database schema version {applied} is older than required ({}).",
                latest()
            ),
        }
    }
}

/// Read-only. Anything that cannot be upgraded safely is an error.
pub async fn inspect(db: &mut SqliteConnection) -> anyhow::Result<State> {
    let tables: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'")
            .fetch_all(&mut *db)
            .await?;
    let foreign =
        "This database was not created by TokReef. Choose a new empty database. Nothing was changed.";
    let own_objects = tables.iter().any(|name| name != HISTORY);
    let rows: Vec<(i64, bool, Vec<u8>)> = if tables.iter().any(|name| name == HISTORY) {
        sqlx::query_as("SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&mut *db)
            .await?
    } else {
        let layout: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut *db)
            .await?;
        anyhow::ensure!(layout == 0, foreign);
        Vec::new()
    };
    let Some(newest) = rows.last().map(|row| row.0) else {
        anyhow::ensure!(!own_objects, foreign);
        return Ok(State::Empty);
    };
    anyhow::ensure!(
        newest <= latest(),
        "Database schema version {newest} is newer than this program supports ({}). Use a matching or newer release.",
        latest()
    );
    for (row, known) in rows.iter().zip(migrator().iter()) {
        let (version, success, checksum) = row;
        anyhow::ensure!(
            *success,
            "Migration {version} did not finish. Restore the backup taken before the upgrade."
        );
        anyhow::ensure!(
            *version == known.version && checksum[..] == known.checksum[..],
            "Migration {version} recorded in the database does not match this program. Use the matching release."
        );
    }
    Ok(if newest == latest() {
        State::Current
    } else {
        State::Behind { applied: newest }
    })
}

/// Create the schema in an empty database. Runs inside the caller's transaction.
pub(super) async fn create(db: &mut SqliteConnection) -> anyhow::Result<()> {
    migrator().run(db).await?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Upgrade {
    pub from: i64,
    pub to: i64,
}

/// Apply every pending step in one transaction, or none of them.
pub async fn upgrade(path: &str) -> anyhow::Result<Upgrade> {
    let mut db = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path)).await?;
    let mut tx = db.begin_with("BEGIN EXCLUSIVE").await?;
    let applied = match inspect(&mut tx).await? {
        State::Empty => anyhow::bail!("The database is empty. Start the gateway to create the schema."),
        State::Current => {
            compare(&mut tx, latest()).await?.require_critical()?;
            return Ok(Upgrade {
                from: latest(),
                to: latest(),
            })
        }
        State::Behind { applied } => applied,
    };
    let check: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut *tx)
        .await?;
    anyhow::ensure!(check == "ok", "Database integrity check failed");
    migrator().run(&mut *tx).await?;
    let drift = compare(&mut tx, latest()).await?;
    drift.require_critical()?;
    if !drift.is_intact() {
        tracing::warn!(%drift, "Lookup indexes differ after upgrade. Run doctor");
    }
    tx.commit().await?;
    db.close().await?;
    Ok(Upgrade {
        from: applied,
        to: latest(),
    })
}

/// Difference between a database and the schema this program would create.
#[derive(Debug, Default)]
pub struct Drift {
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    // Determined from the bundled schema, never from the potentially changed index.
    critical: Vec<String>,
    /// Additional objects created by operators or backup tools.
    pub extra: Vec<String>,
}
impl Drift {
    pub(super) fn require_critical(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.critical.is_empty(),
            "Required database tables or unique indexes are missing or changed: {}. Run doctor and restore the verified schema.",
            self.critical.join(", "));
        Ok(())
    }
    pub fn is_intact(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty()
    }
}
impl std::fmt::Display for Drift {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Missing: [{}]. Changed: [{}].",
            self.missing.join(", "),
            self.changed.join(", ")
        )
    }
}

pub async fn compare(db: &mut SqliteConnection, version: i64) -> anyhow::Result<Drift> {
    let mut reference = SqliteConnection::connect("sqlite::memory:").await?;
    for step in migrator().iter().filter(|step| step.version <= version) {
        sqlx::raw_sql(step.sql.clone()).execute(&mut reference).await?;
    }
    let expected = shape(&mut reference).await?;
    let actual = shape(db).await?;
    let mut drift = Drift::default();
    for (name, sql) in &expected {
        match actual.get(name) {
            None => drift.missing.push(name.clone()),
            Some(found) if found != sql => drift.changed.push(name.clone()),
            Some(_) => continue,
        }
        // Only ordinary lookup indexes may drift without stopping service.
        if !sql.starts_with("CREATE INDEX ") || actual.get(name).is_some_and(|s| !s.starts_with("CREATE INDEX ")) {
            drift.critical.push(name.clone());
        }
    }
    drift.extra = actual
        .into_keys()
        .filter(|name| !expected.contains_key(name))
        .collect();
    Ok(drift)
}

async fn shape(db: &mut SqliteConnection) -> anyhow::Result<BTreeMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, coalesce(sql,'') FROM sqlite_master
         WHERE name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, sql)| (name, sql.replace("\r\n", "\n")))
        .collect())
}
