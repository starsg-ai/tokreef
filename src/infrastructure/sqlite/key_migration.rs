use crate::{
    application::credentials::{Envelope, KeyProtector},
    auth::service::hash_sk,
};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::BTreeMap;

/// Result of checking every active employee key. Contains record IDs, never keys.
#[derive(Debug, Default)]
pub struct Audit {
    pub checked: u64,
    pub problems: Vec<String>,
    /// Master key versions that opened none of the records sealed with them.
    pub unusable: Vec<i64>,
}

/// Verify active credentials and optionally rewrap them. Never change the schema.
///
/// Authentication compares digests only, so one damaged record must not stop
/// everybody else. A master key that opens nothing means a wrong or missing key
/// file and is still fatal. Rewrapping requires every record to be readable.
pub async fn verify(pool: &SqlitePool, keys: &dyn KeyProtector, rewrap: bool) -> anyhow::Result<Audit> {
    let mut tx = pool.begin().await?;
    let audit = scan(&mut tx, keys, rewrap).await?;
    anyhow::ensure!(
        audit.unusable.is_empty(),
        "Master key versions {:?} cannot open any stored employee key. Restore the original key directory.",
        audit.unusable
    );
    anyhow::ensure!(
        !rewrap || audit.problems.is_empty(),
        "Resolve damaged records before rewrapping: {}",
        audit.problems.join("; ")
    );
    tx.commit().await?;
    for problem in &audit.problems {
        tracing::error!(%problem, "Employee key needs attention");
    }
    Ok(audit)
}

pub(super) async fn scan(
    db: &mut SqliteConnection,
    keys: &dyn KeyProtector,
    rewrap: bool,
) -> anyhow::Result<Audit> {
    let sql="SELECT k.id,k.user_id,k.sk_hash,k.sk_ciphertext,k.key_version,k.format_version,u.is_active AS enabled FROM secret_keys k LEFT JOIN users u ON u.id=k.user_id WHERE k.is_active=1 AND k.id>? ORDER BY k.id LIMIT 256";
    let mut last = String::new();
    let mut audit = Audit::default();
    let mut opened: BTreeMap<i64, bool> = BTreeMap::new();
    let empty_id: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM secret_keys WHERE id='')")
        .fetch_one(&mut *db)
        .await?;
    if empty_id {
        audit.problems.push("a record has an empty identifier".into());
    }
    loop {
        let rows = sqlx::query(sql).bind(&last).fetch_all(&mut *db).await?;
        if rows.is_empty() {
            break;
        }
        for row in rows {
            last = row.try_get("id")?;
            audit.checked += 1;
            let uid: String = row.try_get("user_id")?;
            let hash: String = row.try_get("sk_hash")?;
            if row.try_get::<Option<bool>, _>("enabled")? != Some(true) {
                audit
                    .problems
                    .push(format!("{last}: active key on a missing or disabled account"));
            }
            let version: i64 = row.try_get("key_version")?;
            let record = Envelope {
                ciphertext: row.try_get("sk_ciphertext")?,
                format: row.try_get("format_version")?,
                version,
            };
            let clear = keys.open(&uid, &last, &record).ok();
            *opened.entry(version).or_default() |= clear.is_some();
            let Some(clear) = clear else {
                audit
                    .problems
                    .push(format!("{last}: cannot be opened with master key v{version}"));
                continue;
            };
            if clear.is_empty() || hash_sk(&clear) != hash {
                audit
                    .problems
                    .push(format!("{last}: stored key does not match its digest"));
                continue;
            }
            if rewrap && version != keys.version() {
                let sealed = keys.seal(&uid, &last, &clear)?;
                anyhow::ensure!(
                    keys.open(&uid, &last, &sealed)? == clear,
                    "Key verification failed"
                );
                let r=sqlx::query("UPDATE secret_keys SET sk_ciphertext=?,key_version=?,format_version=? WHERE id=? AND key_version=? AND is_active=1")
                    .bind(sealed.ciphertext).bind(sealed.version).bind(sealed.format).bind(&last).bind(version).execute(&mut *db).await?;
                anyhow::ensure!(r.rows_affected() == 1, "Credential changed during migration");
            }
        }
    }
    audit.unusable = opened
        .into_iter()
        .filter_map(|(version, usable)| (!usable).then_some(version))
        .collect();
    Ok(audit)
}
