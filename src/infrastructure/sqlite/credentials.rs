use crate::{
    application::credentials::{Change, Credentials, Envelope, KeyProtector},
    auth::service::{generate_sk, hash_sk},
    error::AppError,
    tz,
    user::model::{User, UserResponse},
};
use sqlx::{SqliteConnection, SqlitePool};
use std::sync::Arc;
use uuid::Uuid;

pub struct KeyDb {
    pub pool: SqlitePool,
    pub provider: Arc<dyn KeyProtector>,
}
impl std::ops::Deref for KeyDb {
    type Target = SqlitePool;
    fn deref(&self) -> &Self::Target {
        &self.pool
    }
}
fn denied() -> AppError {
    AppError::Unauthorized("Credential no longer active".into())
}
fn stale() -> AppError {
    AppError::Conflict("Account changed. Refresh and retry.".into())
}
pub(super) async fn audit(
    conn: &mut SqliteConnection,
    actor: Option<&str>,
    action: &str,
    target: &str,
    kind: &str,
) -> Result<(), AppError> {
    sqlx::query("INSERT INTO admin_audit_log (id,admin_user_id,action,target_type,target_id,details,created_at) VALUES (?,?,?,'employee_key',?,?,?)")
        .bind(Uuid::new_v4().to_string()).bind(actor).bind(action).bind(target).bind(kind).bind(tz::now()).execute(conn).await?;
    Ok(())
}
pub(super) async fn issue(
    conn: &mut SqliteConnection,
    provider: &dyn KeyProtector,
    user: &str,
) -> Result<(String, String, String), AppError> {
    let id = Uuid::new_v4().to_string();
    let (clear, hash, prefix) = generate_sk();
    let sealed = provider.seal(user, &id, &clear)?;
    if sealed.version != provider.version()
        || sealed.format <= 0
        || provider.open(user, &id, &sealed)? != clear
    {
        return Err(AppError::CredentialUnavailable);
    }
    sqlx::query("INSERT INTO secret_keys (id,user_id,sk_hash,sk_prefix,is_active,created_at,sk_ciphertext,key_version,format_version) VALUES (?,?,?,?,1,?,?,?,?)")
        .bind(&id).bind(user).bind(hash).bind(&prefix).bind(tz::now()).bind(sealed.ciphertext).bind(sealed.version).bind(sealed.format).execute(conn).await?;
    Ok((id, clear, prefix))
}

async fn recover(
    conn: &mut SqliteConnection,
    provider: &dyn KeyProtector,
    user: &str,
    id: Option<&str>,
    version: Option<i64>,
) -> Result<Option<String>, AppError> {
    let row=sqlx::query_as::<_,(String,String,String,i64,i64)>("SELECT k.id,k.sk_hash,k.sk_ciphertext,k.key_version,k.format_version FROM secret_keys k JOIN users u ON k.user_id=u.id WHERE k.user_id=? AND k.is_active=1 AND u.is_active=1 AND (? IS NULL OR k.id=?) AND (? IS NULL OR u.auth_version=?)")
        .bind(user).bind(id).bind(id).bind(version).bind(version).fetch_optional(conn).await?;
    let Some((kid, hash, ciphertext, version, format)) = row else {
        return Ok(None);
    };
    let clear = provider
        .open(
            user,
            &kid,
            &Envelope {
                ciphertext,
                version,
                format,
            },
        )
        .map_err(|_| {
            tracing::error!("Credential verification failed; delivery refused");
            AppError::CredentialUnavailable
        })?;
    if hash_sk(&clear) != hash {
        return Err(AppError::Internal("Credential verification failed".into()));
    }
    Ok(Some(clear))
}

#[async_trait::async_trait]
impl Credentials for KeyDb {
    async fn denied(&self, user: &str) -> Result<(), AppError> {
        let mut conn = self.pool.acquire().await?;
        audit(&mut conn, None, "credential_denied", user, "self").await
    }
    async fn has_key(&self, user: &str) -> Result<bool, AppError> {
        Ok(
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM secret_keys WHERE user_id=? AND is_active=1)")
                .bind(user)
                .fetch_one(&self.pool)
                .await?,
        )
    }
    async fn authenticate(&self, digest: &str) -> Result<Option<(String, i64)>, AppError> {
        // Preserve the active-key index while avoiding a reprepare on each
        // rebind. Always recheck the key and employee in the same statement.
        sqlx::query_as(
            "SELECT u.id, u.auth_version FROM secret_keys k JOIN users u ON u.id = k.user_id \
             WHERE k.sk_hash = (SELECT ?1) AND k.is_active = 1 AND u.is_active = 1",
        )
        .bind(digest)
        .fetch_optional(&self.pool)
        .await
        .map_err(|_| AppError::CredentialUnavailable)
    }
    async fn version(&self, user: &str) -> Result<i64, AppError> {
        sqlx::query_scalar("SELECT auth_version FROM users WHERE id=? AND is_active=1")
            .bind(user)
            .fetch_optional(&self.pool)
            .await
            .map_err(|_| AppError::CredentialUnavailable)?
            .ok_or_else(denied)
    }
    async fn change(
        &self,
        admin: &str,
        user: &str,
        expected: i64,
        action: Change,
    ) -> Result<UserResponse, AppError> {
        let mut tx = self.pool.begin().await?;
        // First statement is a conditional write: acquire the SQLite writer lock before reading.
        let enable = matches!(action, Change::Enable);
        let active = !matches!(action, Change::Disable);
        let r = sqlx::query(
            "UPDATE users SET auth_version=auth_version+1, is_active=?, updated_at=?
             WHERE id=? AND auth_version=? AND is_active=?
               AND (?=0 OR EXISTS(SELECT 1 FROM secret_keys WHERE user_id=? AND is_active=1))",
        )
        .bind(active)
        .bind(tz::now())
        .bind(user)
        .bind(expected)
        .bind(!enable)
        .bind(matches!(action, Change::Revoke))
        .bind(user)
        .execute(&mut *tx)
        .await?;
        let u = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=?")
            .bind(user)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| AppError::NotFound("Employee not found".into()))?;
        if r.rows_affected() == 0 {
            if matches!(action, Change::Revoke) && u.is_active {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM secret_keys WHERE user_id=? AND is_active=1)",
                )
                .bind(user)
                .fetch_one(&mut *tx)
                .await?;
                if !exists {
                    tx.rollback().await?;
                    return Ok(UserResponse::from_user(u, None));
                }
            }
            return Err(stale());
        }
        sqlx::query("UPDATE secret_keys SET is_active=0,revoked_at=?,sk_ciphertext='',key_version=0,format_version=0 WHERE user_id=? AND is_active=1").bind(tz::now()).bind(user).execute(&mut *tx).await?;
        let mut resp = UserResponse::from_user(u, None);
        if matches!(action, Change::Rotate) {
            let (_, clear, prefix) = issue(&mut tx, self.provider.as_ref(), user).await?;
            resp.secret_key = Some(clear);
            resp.sk_prefix = Some(prefix);
        }
        audit(&mut tx, Some(admin), action.label(), user, "admin").await?;
        tx.commit().await?;
        Ok(resp)
    }
    async fn reveal(&self, user: &str, version: i64, reason: &str) -> Result<String, AppError> {
        let mut tx = self.pool.begin().await?;
        let clear = recover(&mut tx, self.provider.as_ref(), user, None, Some(version)).await;
        let action = match &clear {
            Ok(Some(_)) => "reveal_key",
            Ok(None) => "key_unavailable",
            Err(_) => "delivery_error",
        };
        // SQLite cannot promote a stale read snapshot after a concurrent writer commits.
        audit(&mut tx, None, action, user, reason).await?;
        tx.commit().await?;
        clear?.ok_or_else(|| AppError::Forbidden("No active key. Ask an administrator to issue one.".into()))
    }
    async fn download(&self, admin: &str, batch: &str) -> Result<String, AppError> {
        let mut tx = self.pool.begin().await?;
        let permitted: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM admin_users WHERE id=? AND role='super_admin' AND is_active=1)",
        )
        .bind(admin)
        .fetch_one(&mut *tx)
        .await?;
        if !permitted {
            return Err(AppError::Forbidden("Super administrator required".into()));
        }

        let source = sqlx::query_as::<_,(String,String)>(
            "SELECT result_csv, issued_key_refs FROM batch_imports
             WHERE id=? AND admin_user_id=? AND result_expires_at>? AND status='completed' AND result_csv IS NOT NULL"
        ).bind(batch).bind(admin).bind(tz::now()).fetch_optional(&mut *tx).await?;
        let Some((csv, refs)) = source else {
            audit(&mut tx, Some(admin), "download_denied", batch, "batch").await?;
            tx.commit().await?;
            return Err(AppError::Forbidden("Batch unavailable".into()));
        };
        let refs: Vec<(usize, String, String)> = serde_json::from_str(&refs).map_err(|_| stale())?;
        let mut refs = refs.into_iter().peekable();
        let mut input = csv::Reader::from_reader(csv.as_bytes());
        let mut output = csv::Writer::from_writer(Vec::new());
        output
            .write_record(input.headers().map_err(|_| stale())?)
            .map_err(|_| stale())?;
        for (i, row) in input.records().enumerate() {
            let mut row: Vec<String> = row.map_err(|_| stale())?.iter().map(str::to_owned).collect();
            if row.len() != 9 {
                return Err(stale());
            }
            row[7].clear();
            if refs.peek().is_some_and(|r| r.0 == i) {
                let (_, user, kid) = refs.next().unwrap();
                match recover(&mut tx, self.provider.as_ref(), &user, Some(&kid), None).await? {
                    Some(key) => row[7] = key,
                    None => {
                        row[6] = "unavailable".into();
                        row[8] = "Original key no longer available".into();
                    }
                }
            }
            output.write_record(row).map_err(|_| stale())?;
        }
        if refs.next().is_some() {
            return Err(stale());
        }
        let result = String::from_utf8(output.into_inner().map_err(|_| stale())?).map_err(|_| stale())?;
        // Reject expiration or invalidation during a long download before releasing bytes.
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM batch_imports WHERE id=? AND result_expires_at>?)",
        )
        .bind(batch)
        .bind(tz::now())
        .fetch_one(&mut *tx)
        .await?;
        if !valid {
            return Err(AppError::Forbidden("Batch expired".into()));
        }
        audit(&mut tx, Some(admin), "download_keys", batch, "batch").await?;
        tx.commit().await?;
        Ok(result)
    }
}
