use crate::{application::intents::*, error::AppError};
use sqlx::{SqliteConnection, SqlitePool};

fn changed(n: u64) -> Result<(), AppError> {
    if n == 1 {
        Ok(())
    } else {
        Err(AppError::Conflict("Dispatch state changed".into()))
    }
}

// This deletion is rolled back along with the debit or usage insert on any error.
pub(super) async fn consume(
    db: &mut SqliteConnection,
    item: &crate::application::settlement::UsageEntry<'_>,
) -> Result<bool, AppError> {
    let receipt: Option<(String, i64)> = sqlx::query_as(
        "DELETE FROM settlement_intents
        WHERE request_id=?1 AND user_id=?2 AND model_name=?3 AND owner_id=?4 AND is_deleted=0
        AND NOT EXISTS(SELECT 1 FROM usage_records WHERE request_id=?1)
        AND (state='pending' OR (state='review' AND reason='expired')) RETURNING state,gmt_create",
    )
    .bind(item.request_id)
    .bind(item.user_id)
    .bind(item.model_name)
    .bind(item.owner_id)
    .fetch_optional(&mut *db)
    .await?;
    let Some((state, created)) = receipt else {
        return Ok(false);
    };
    if state == "review" {
        let day: i32 = sqlx::query_scalar("SELECT reset_day_of_month FROM quota_configs WHERE id=1")
            .fetch_one(db)
            .await?;
        let time = jiff::Timestamp::from_millisecond(created).map_err(|_| AppError::PolicyInvalid)?;
        if crate::tz::local(time) < super::quota_service::period(day) {
            return Err(AppError::Conflict("Previous period requires review".into()));
        }
    }
    Ok(true)
}

#[async_trait::async_trait]
impl IntentStore for SqlitePool {
    async fn register(&self, batch: &[Dispatch]) -> Result<(), AppError> {
        insert(&mut *self.acquire().await?, batch).await
    }
    async fn cancel_unsent(&self, id: &str, owner: &str) -> Result<(), AppError> {
        changed(
            sqlx::query(
                "DELETE FROM settlement_intents WHERE request_id=? AND owner_id=? AND state='pending'",
            )
            .bind(id)
            .bind(owner)
            .execute(self)
            .await?
            .rows_affected(),
        )
    }
    async fn flag(
        &self,
        id: &str,
        owner: &str,
        reason: &'static str,
        provider: &str,
    ) -> Result<(), AppError> {
        changed(sqlx::query("UPDATE settlement_intents SET state='review',reason=?,provider_request_id=?,lease_until_ms=0,gmt_modified=?
            WHERE request_id=? AND owner_id=? AND (state='pending' OR (state='review' AND reason='expired'))")
            .bind(reason).bind(provider).bind(now()).bind(id).bind(owner).execute(self).await?.rows_affected())
    }
    async fn maintain(&self, owner: &str, live: &[String], t: i64) -> Result<u64, AppError> {
        if !live.is_empty() {
            let ids = serde_json::to_string(live).map_err(|_| AppError::PolicyInvalid)?;
            sqlx::query(
                "UPDATE settlement_intents SET lease_until_ms=?,gmt_modified=?
                WHERE owner_id=? AND state='pending' AND is_deleted=0 AND lease_until_ms BETWEEN ? AND ?
                AND request_id IN (SELECT value FROM json_each(?))",
            )
            .bind(t + LEASE_MS)
            .bind(t)
            .bind(owner)
            .bind(t + 1)
            .bind(t + 60_000)
            .bind(ids)
            .execute(self)
            .await?;
        }
        // A single compare-and-update statement serializes concurrent sweepers.
        Ok(sqlx::query("UPDATE settlement_intents SET state='review',reason='expired',lease_until_ms=0,gmt_modified=?1
            WHERE id IN (SELECT id FROM settlement_intents WHERE state='pending' AND is_deleted=0 AND lease_until_ms<=?1
              ORDER BY lease_until_ms,id LIMIT 100) AND state='pending' AND lease_until_ms<=?1")
            .bind(t).execute(self).await?.rows_affected())
    }

    async fn receipts(&self, f: Filter) -> Result<(Vec<Receipt>, i64), AppError> {
        let state = f.state.as_deref().unwrap_or("review");
        if !matches!(state, "review" | "pending" | "closed") {
            return Err(AppError::BadRequest("Unknown receipt state".into()));
        }
        let offset = (f.page.unwrap_or(1).clamp(1, 1_000_000) - 1) * 25;
        let filter=" WHERE is_deleted=0 AND state=?1 AND (?2 IS NULL OR user_id=?2) AND (?3 IS NULL OR model_name=?3)
            AND (?4 IS NULL OR request_id=?4) AND (?5 IS NULL OR gmt_create>=?5) AND (?6 IS NULL OR gmt_create<=?6)";
        let count = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT count(*) FROM settlement_intents")
            .push(filter)
            .sql();
        let list = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT * FROM settlement_intents")
            .push(filter)
            .push(" ORDER BY gmt_modified DESC,id DESC LIMIT 25 OFFSET ?7")
            .sql();
        let total = sqlx::query_scalar(count)
            .bind(state)
            .bind(&f.user_id)
            .bind(&f.model)
            .bind(&f.request_id)
            .bind(f.start)
            .bind(f.end)
            .fetch_one(self)
            .await?;
        let rows = sqlx::query_as(list)
            .bind(state)
            .bind(&f.user_id)
            .bind(&f.model)
            .bind(&f.request_id)
            .bind(f.start)
            .bind(f.end)
            .bind(offset)
            .fetch_all(self)
            .await?;
        Ok((rows, total))
    }
    async fn close_unbilled(&self, id: &str, admin: &str, evidence: &str) -> Result<(), AppError> {
        if !(3..=96).contains(&evidence.len())
            || !evidence
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || evidence.starts_with("sk-")
        {
            return Err(AppError::BadRequest("Use a billing case reference".into()));
        }
        let mut tx = self.begin_with("BEGIN IMMEDIATE").await?;
        changed(sqlx::query("UPDATE settlement_intents SET state='closed',reason='unbilled',gmt_modified=?1
            WHERE request_id=?2 AND state='review' AND is_deleted=0 AND NOT EXISTS (SELECT 1 FROM usage_records WHERE request_id=?2)")
            .bind(now()).bind(id).execute(&mut *tx).await?.rows_affected())?;
        super::audit::record(
            &mut tx,
            Some(admin),
            "settlement.close_unbilled",
            "settlement_intent",
            id,
            serde_json::json!({"evidence":evidence,"reason":"unbilled"}),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

pub(super) async fn insert(connection: &mut SqliteConnection, batch: &[Dispatch]) -> Result<(), AppError> {
    if !(1..=16).contains(&batch.len()) {
        return Err(AppError::PolicyInvalid);
    }
    let t = now();
    let payload = serde_json::to_string(batch).map_err(|_| AppError::PolicyInvalid)?;
    // One statement per batch. A duplicate final ID trips NOT NULL
    // and a duplicate live ID trips UNIQUE, rolling back the entire batch.
    let result=sqlx::query("INSERT INTO settlement_intents
            (request_id,user_id,model_name,upstream_model,operation,response_mode,route_ref,owner_id,lease_until_ms,gmt_create,gmt_modified)
            SELECT CASE WHEN NOT EXISTS (SELECT 1 FROM usage_records WHERE request_id=j.value->>'request_id')
                    THEN j.value->>'request_id' END,
                   j.value->>'user_id',j.value->>'model',j.value->>'upstream_model',j.value->>'operation',
                   CASE WHEN j.value->>'streaming' THEN 'stream' ELSE 'standard' END,
                   j.value->>'route',j.value->>'owner_id',?2,?3,?3 FROM json_each(?1) AS j")
            .bind(payload).bind(t+LEASE_MS).bind(t).execute(connection).await?;
    if result.rows_affected() != batch.len() as u64 {
        return Err(AppError::PolicyInvalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::{gateway::GatewayStore, settlement::UsageEntry};
    fn dispatch(id: &str) -> Dispatch {
        Dispatch {
            request_id: id.into(),
            owner_id: "worker".into(),
            user_id: "user".into(),
            model: "model".into(),
            upstream_model: "model".into(),
            operation: "chat".into(),
            streaming: false,
            route: "route".into(),
        }
    }

    #[tokio::test]
    async fn registration_savepoint_does_not_undo_settlement_or_ack_a_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                sqlx::sqlite::SqliteConnectOptions::new()
                    .filename(dir.path().join("group.db"))
                    .create_if_missing(true),
            )
            .await
            .unwrap();
        crate::infrastructure::sqlite::startup::initialize_schema(
            &db,
            &crate::config::AppConfig::default().quota,
        )
        .await
        .unwrap();
        sqlx::query("INSERT INTO quota_grant(id,owner_type,owner_id,amount_microcents,grant_kind,valid_to,category,created_at,updated_at)
            VALUES ('g','user','user',100,'one_time','2099-01-01','topup','now','now')").execute(&db).await.unwrap();
        let q = Registrations::default();
        let mut item = UsageEntry {
            owner_id: "worker",
            request_id: "a",
            user_id: "user",
            model_name: "model",
            usage: Default::default(),
            cost: 20,
            due: 20,
            review: None,
            currency: "USD",
            latency_ms: 0,
            status_code: 200,
            error_message: None,
        };
        db.register(&[dispatch("a")]).await.unwrap();
        let valid = q.test_enqueue(dispatch("b"));
        db.commit_with_registrations(&item, Some(&q)).await.unwrap();
        assert!(valid.await);
        // The second registration conflicts with a finalized ID. No partial batch.
        item.request_id = "b";
        let rejected = q.test_enqueue(dispatch("c"));
        let duplicate = q.test_enqueue(dispatch("a"));
        db.commit_with_registrations(&item, Some(&q)).await.unwrap();
        assert!(!rejected.await);
        assert!(!duplicate.await);
        db.register(&[dispatch("c")]).await.unwrap();
        item.request_id = "c";
        sqlx::raw_sql(
            "CREATE TRIGGER fail_commit AFTER INSERT ON usage_records BEGIN
        INSERT INTO user_model_access(id,user_id,model,created_at) VALUES ('test','absent','model','now');
        END; PRAGMA defer_foreign_keys=ON;",
        )
        .execute(&db)
        .await
        .unwrap();
        let waiting = q.test_enqueue(dispatch("d"));
        assert!(db.commit_with_registrations(&item, Some(&q)).await.is_err());
        assert!(!waiting.await);
        let totals:(i64,i64,String)=sqlx::query_as("SELECT (SELECT used_microcents FROM quota_grant),(SELECT count(*) FROM usage_records),group_concat(request_id) FROM settlement_intents").fetch_one(&db).await.unwrap();
        assert_eq!(totals, (40, 2, "c".into()));
    }
}
