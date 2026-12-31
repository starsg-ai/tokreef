#[cfg(test)]
use sqlx::SqlitePool;

#[cfg(test)]
use crate::model_access::repository as repo;

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        for stmt in [
            "CREATE TABLE user_model_access (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, model TEXT NOT NULL, \
             created_at TEXT NOT NULL, UNIQUE(user_id, model))",
            "CREATE TABLE model_preset (id TEXT PRIMARY KEY, name TEXT NOT NULL DEFAULT '', description TEXT NOT NULL DEFAULT '', \
             created_by TEXT NOT NULL DEFAULT '', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE TABLE model_preset_item (id TEXT PRIMARY KEY, preset_id TEXT NOT NULL, model TEXT NOT NULL, \
             UNIQUE(preset_id, model))",
        ] {
            sqlx::query(stmt).execute(&pool).await.unwrap();
        }
        pool
    }

    #[tokio::test]
    async fn list_add_remove_and_has() {
        let pool = setup().await;
        repo::add_user_model(&pool, "u", "claude").await.unwrap();
        repo::add_user_model(&pool, "u", "claude").await.unwrap(); // Idempotent.
        repo::add_user_model(&pool, "u", "gpt").await.unwrap();
        assert_eq!(repo::list_user_models(&pool, "u").await.unwrap().len(), 2);
        assert!(repo::user_has_model(&pool, "u", "claude").await.unwrap());
        repo::remove_user_model(&pool, "u", "claude").await.unwrap();
        assert!(!repo::user_has_model(&pool, "u", "claude").await.unwrap());
    }

    #[tokio::test]
    async fn explicit_access_is_required() {
        let pool = setup().await;
        assert!(!repo::user_has_model(&pool, "u", "claude").await.unwrap());
        repo::add_user_model(&pool, "u", "claude").await.unwrap();
        assert!(repo::user_has_model(&pool, "u", "claude").await.unwrap());
        assert!(!repo::user_has_model(&pool, "u", "other").await.unwrap());
    }

    #[tokio::test]
    async fn apply_preset_copies_and_is_independent() {
        let pool = setup().await;
        let p = repo::create_preset(&pool, "基础档", "", "admin").await.unwrap();
        repo::add_preset_item(&pool, &p.id, "claude").await.unwrap();
        repo::add_preset_item(&pool, &p.id, "gpt").await.unwrap();

        sqlx::raw_sql("CREATE TABLE admin_audit_log(id TEXT,admin_user_id TEXT,action TEXT,target_type TEXT,target_id TEXT,details TEXT,created_at TEXT);
    CREATE TABLE model_configs(model_name TEXT,is_enabled INTEGER);
    INSERT INTO model_configs SELECT model,1 FROM model_preset_item;").execute(&pool).await.unwrap();
        let n = repo::change_access(
            &pool,
            crate::application::budget::Actor::Admin(&p.created_by, true),
            "u",
            repo::Change::Preset(&p.id),
        )
        .await
        .unwrap();
        assert_eq!(n, 2);
        assert_eq!(repo::list_user_models(&pool, "u").await.unwrap().len(), 2);

        // Adding a model to a preset leaves previously applied copies unchanged.
        repo::add_preset_item(&pool, &p.id, "gemini").await.unwrap();
        assert_eq!(repo::list_user_models(&pool, "u").await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn presets_scoped_to_creator() {
        let pool = setup().await;
        repo::create_preset(&pool, "alice 档", "", "alice").await.unwrap();
        repo::create_preset(&pool, "bob 档", "", "bob").await.unwrap();
        // Creators see only their own presets.
        assert_eq!(
            repo::list_presets_by_creator(&pool, "alice").await.unwrap().len(),
            1
        );
        assert_eq!(
            repo::list_presets_by_creator(&pool, "bob").await.unwrap().len(),
            1
        );
        assert_eq!(
            repo::list_presets_by_creator(&pool, "carol").await.unwrap().len(),
            0
        );
    }
}
