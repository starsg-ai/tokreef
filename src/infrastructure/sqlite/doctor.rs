//! Read-only diagnosis. Safe to run while the gateway is serving traffic.
use super::{key_migration, migrate};
use crate::application::credentials::KeyProtector;
use sqlx::{sqlite::SqliteConnectOptions, Connection, SqliteConnection};

#[derive(Debug, Default)]
pub struct Report {
    pub notes: Vec<String>,
    pub problems: Vec<String>,
}

pub async fn examine(path: &str, keys: anyhow::Result<&dyn KeyProtector>) -> anyhow::Result<Report> {
    let options = SqliteConnectOptions::new().filename(path).read_only(true);
    let mut db = SqliteConnection::connect_with(&options).await?;
    let mut tx = db.begin().await?;
    let mut report = Report::default();

    let damage: Vec<String> = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_all(&mut *tx)
        .await?;
    if damage != ["ok"] {
        report
            .problems
            .extend(damage.into_iter().map(|line| format!("integrity: {line}")));
    }
    let orphans: i64 = sqlx::query_scalar("SELECT count(*) FROM pragma_foreign_key_check")
        .fetch_one(&mut *tx)
        .await?;
    if orphans > 0 {
        report
            .problems
            .push(format!("{orphans} rows reference missing records"));
    }

    let version = match migrate::inspect(&mut tx).await {
        Ok(migrate::State::Empty) => {
            report.notes.push("the database is empty".into());
            return Ok(report);
        }
        Ok(migrate::State::Current) => migrate::latest(),
        Ok(state @ migrate::State::Behind { applied }) => {
            report
                .problems
                .push(format!("{state} Back up, then run the migrate command."));
            applied
        }
        Err(error) => {
            report.problems.push(error.to_string());
            return Ok(report);
        }
    };
    report.notes.push(format!("schema version {version}"));
    let drift = migrate::compare(&mut tx, version).await?;
    let named = |kind: &str, names: Vec<String>| {
        names
            .into_iter()
            .map(|name| format!("{kind}: {name}"))
            .collect::<Vec<_>>()
    };
    report
        .problems
        .extend(named("missing schema object", drift.missing));
    report
        .problems
        .extend(named("changed schema object", drift.changed));
    report
        .notes
        .extend(named("additional schema object", drift.extra));

    match keys {
        Ok(keys) => {
            let audit = key_migration::scan(&mut tx, keys, false).await?;
            report
                .notes
                .push(format!("{} active employee keys checked", audit.checked));
            report
                .problems
                .extend(audit.problems.into_iter().map(|p| format!("employee key {p}")));
        }
        Err(error) => report.problems.push(format!("master keys: {error}")),
    }
    Ok(report)
}
