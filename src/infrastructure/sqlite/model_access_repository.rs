use sqlx::SqlitePool;
use uuid::Uuid;

use crate::error::AppError;
use crate::tz;

use crate::model_access::model::ModelPreset;

// User model lists

pub async fn add_user_model(
    pool: impl sqlx::SqliteExecutor<'_>,
    user_id: &str,
    model: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO user_model_access (id, user_id, model, created_at) VALUES (?, ?, ?, ?) \
         ON CONFLICT(user_id, model) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user_id)
    .bind(model)
    .bind(tz::now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn remove_user_model(
    pool: impl sqlx::SqliteExecutor<'_>,
    user_id: &str,
    model: &str,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM user_model_access WHERE user_id = ? AND model = ?")
        .bind(user_id)
        .bind(model)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn list_user_models(pool: &SqlitePool, user_id: &str) -> Result<Vec<String>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT model FROM user_model_access WHERE user_id = ? ORDER BY model")
            .bind(user_id)
            .fetch_all(pool)
            .await?,
    )
}

pub async fn user_has_model(pool: &SqlitePool, user_id: &str, model: &str) -> Result<bool, AppError> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_model_access WHERE user_id = ? AND model = ?")
        .bind(user_id)
        .bind(model)
        .fetch_one(pool)
        .await?;
    Ok(n > 0)
}

// Presets

pub async fn create_preset(
    pool: &SqlitePool,
    name: &str,
    description: &str,
    created_by: &str,
) -> Result<ModelPreset, AppError> {
    let id = Uuid::new_v4().to_string();
    let now = tz::now();
    sqlx::query(
        "INSERT INTO model_preset (id, name, description, created_by, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(description)
    .bind(created_by)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(
        sqlx::query_as::<_, ModelPreset>("SELECT * FROM model_preset WHERE id = ?")
            .bind(&id)
            .fetch_one(pool)
            .await?,
    )
}

/// List only the creator's private presets.
pub async fn list_presets_by_creator(
    pool: &SqlitePool,
    created_by: &str,
) -> Result<Vec<ModelPreset>, AppError> {
    Ok(sqlx::query_as::<_, ModelPreset>(
        "SELECT * FROM model_preset WHERE created_by = ? ORDER BY created_at DESC",
    )
    .bind(created_by)
    .fetch_all(pool)
    .await?)
}

/// Fetch a preset by ID to check ownership.
pub async fn get_preset(pool: &SqlitePool, preset_id: &str) -> Result<Option<ModelPreset>, AppError> {
    Ok(
        sqlx::query_as::<_, ModelPreset>("SELECT * FROM model_preset WHERE id = ?")
            .bind(preset_id)
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn add_preset_item(pool: &SqlitePool, preset_id: &str, model: &str) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO model_preset_item (id, preset_id, model) VALUES (?, ?, ?) \
         ON CONFLICT(preset_id, model) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(preset_id)
    .bind(model)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn remove_preset_item(pool: &SqlitePool, preset_id: &str, model: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM model_preset_item WHERE preset_id = ? AND model = ?")
        .bind(preset_id)
        .bind(model)
        .execute(pool)
        .await?;
    Ok(())
}

/// Delete the preset and its items. Applied copies remain intact.
pub async fn delete_preset(pool: &SqlitePool, preset_id: &str) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM model_preset_item WHERE preset_id = ?")
        .bind(preset_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM model_preset WHERE id = ?")
        .bind(preset_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn list_preset_items(
    pool: impl sqlx::SqliteExecutor<'_>,
    preset_id: &str,
) -> Result<Vec<String>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT model FROM model_preset_item WHERE preset_id = ? ORDER BY model")
            .bind(preset_id)
            .fetch_all(pool)
            .await?,
    )
}

pub enum Change<'a> {
    Add(&'a str),
    Remove(&'a str),
    Preset(&'a str),
}

pub async fn change_access(
    pool: &SqlitePool,
    actor: crate::application::budget::Actor<'_>,
    user: &str,
    change: Change<'_>,
) -> Result<usize, AppError> {
    use crate::application::budget::Actor;
    let mut tx = pool.begin().await?;
    let (admin, manager, creator) = match actor {
        Actor::Admin(id, _) => (Some(id), None, id),
        Actor::Manager(id) => (None, Some(id), id),
    };
    let (action, value) = match change {
        Change::Add(m) => ("allow_model", m),
        Change::Remove(m) => ("remove_model", m),
        Change::Preset(p) => ("apply_preset", p),
    };
    // Lock before checking scope so a concurrent transfer cannot race this change.
    let audit = super::audit::record(
        &mut tx,
        admin,
        action,
        "user",
        user,
        serde_json::json!({"manager":manager,"value":value}),
    )
    .await?;
    if let Some(manager) = manager {
        let scope: Option<String> = sqlx::query_scalar(
            "SELECT root.id FROM org_node_manager m JOIN org_node root ON m.org_node_id=root.id
            JOIN org_node n ON n.path LIKE root.path || '%' JOIN org_membership link ON link.org_node_id=n.id
            WHERE m.user_id=? AND link.user_id=? LIMIT 1",
        )
        .bind(manager)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        let root = scope.ok_or_else(|| AppError::Forbidden("Outside managed organization".into()))?;
        sqlx::query("UPDATE admin_audit_log SET details=json_set(details,'$.scope',?) WHERE id=?")
            .bind(root)
            .bind(audit)
            .execute(&mut *tx)
            .await?;
    }
    let models = match change {
        Change::Preset(id) => {
            let owned: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM model_preset WHERE id=? AND created_by=?)")
                    .bind(id)
                    .bind(creator)
                    .fetch_one(&mut *tx)
                    .await?;
            if !owned {
                return Err(AppError::Forbidden("Preset unavailable".into()));
            }
            list_preset_items(&mut *tx, id).await?
        }
        Change::Add(m) | Change::Remove(m) => vec![m.to_owned()],
    };
    for model in &models {
        if matches!(change, Change::Remove(_)) {
            remove_user_model(&mut *tx, user, model).await?;
        } else {
            let enabled: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM model_configs WHERE model_name=? AND is_enabled=1)",
            )
            .bind(model)
            .fetch_one(&mut *tx)
            .await?;
            if !enabled {
                return Err(AppError::BadRequest("Model unavailable".into()));
            }
            add_user_model(&mut *tx, user, model).await?;
        }
    }
    tx.commit().await?;
    Ok(models.len())
}
