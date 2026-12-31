use serde::Deserialize;
use sqlx::SqlitePool;

use crate::error::AppError;
use crate::{org, user};

pub use crate::application::queries::{ImportResult, RowError};
#[derive(Debug, Deserialize)]
struct OrgRow {
    code: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    parent_code: String,
}

/// Each managers.csv row adds one manager. Nodes may have multiple managers.
#[derive(Debug, Deserialize)]
struct ManagerRow {
    employee_id: String,
    org_code: String,
}

#[derive(Debug, Deserialize)]
struct MemberRow {
    employee_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    email: String,
    org_code: String,
}

fn strip_bom(data: &[u8]) -> &[u8] {
    if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &data[3..]
    } else {
        data
    }
}

/// Upsert org.csv nodes by code, updating names and parents.
pub async fn import_orgs(pool: &SqlitePool, csv_data: &[u8]) -> Result<ImportResult, AppError> {
    let mut result = ImportResult::default();
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(strip_bom(csv_data));

    for (i, rec) in rdr.deserialize::<OrgRow>().enumerate() {
        let row_num = i + 2;
        let outcome = match rec {
            Ok(row) => upsert_org_node(pool, &row).await,
            Err(e) => Err(AppError::BadRequest(format!("CSV 解析失败: {}", e))),
        };
        match outcome {
            Ok(()) => result.ok += 1,
            Err(e) => {
                result.failed += 1;
                result.errors.push(RowError {
                    row: row_num,
                    message: e.to_string(),
                });
            }
        }
    }
    Ok(result)
}

async fn upsert_org_node(pool: &SqlitePool, row: &OrgRow) -> Result<(), AppError> {
    if row.code.trim().is_empty() {
        return Err(AppError::BadRequest("code 必填".into()));
    }
    // Resolve the parent.
    let parent_id = if row.parent_code.trim().is_empty() {
        None
    } else {
        Some(
            org::repository::get_node_by_code(pool, row.parent_code.trim())
                .await?
                .ok_or_else(|| AppError::BadRequest(format!("parent_code '{}' 不存在", row.parent_code)))?
                .id,
        )
    };
    // Import managers separately from managers.csv via import_managers.
    match org::repository::get_node_by_code(pool, row.code.trim()).await? {
        None => {
            org::repository::create_node(pool, row.code.trim(), &row.name, parent_id.as_deref()).await?;
        }
        Some(existing) => {
            org::repository::update_node_name(pool, &existing.id, &row.name).await?;
            if existing.parent_id.as_deref() != parent_id.as_deref() {
                org::repository::move_node(pool, &existing.id, parent_id.as_deref()).await?;
            }
        }
    }
    Ok(())
}

/// Match org_code and employee_id and insert manager relationships idempotently.
pub async fn import_managers(pool: &SqlitePool, csv_data: &[u8]) -> Result<ImportResult, AppError> {
    let mut result = ImportResult::default();
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(strip_bom(csv_data));

    for (i, rec) in rdr.deserialize::<ManagerRow>().enumerate() {
        let row_num = i + 2;
        let outcome = match rec {
            Ok(row) => upsert_manager(pool, &row).await,
            Err(e) => Err(AppError::BadRequest(format!("CSV 解析失败: {}", e))),
        };
        match outcome {
            Ok(()) => result.ok += 1,
            Err(e) => {
                result.failed += 1;
                result.errors.push(RowError {
                    row: row_num,
                    message: e.to_string(),
                });
            }
        }
    }
    Ok(result)
}

async fn upsert_manager(pool: &SqlitePool, row: &ManagerRow) -> Result<(), AppError> {
    let node = org::repository::get_node_by_code(pool, row.org_code.trim())
        .await?
        .ok_or_else(|| AppError::BadRequest(format!("org_code '{}' 不存在", row.org_code)))?;
    let user = user::repository::find_user_by_employee_id(pool, row.employee_id.trim())
        .await?
        .ok_or_else(|| {
            AppError::BadRequest(format!("employee_id '{}' 不存在(请先导入成员)", row.employee_id))
        })?;
    org::repository::add_manager(pool, &node.id, &user.id).await?;
    Ok(())
}

/// Upsert members.csv users by employee_id, issuing keys for new accounts.
/// Create org_membership by org_code.
pub async fn import_members(
    pool: &super::credentials::KeyDb,
    csv_data: &[u8],
    admin: &str,
) -> Result<ImportResult, AppError> {
    let mut result = ImportResult::default();
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(strip_bom(csv_data));

    for (i, rec) in rdr.deserialize::<MemberRow>().enumerate() {
        let row_num = i + 2;
        let outcome = match rec {
            Ok(row) => upsert_member(pool, &row, admin).await,
            Err(e) => Err(AppError::BadRequest(format!("CSV 解析失败: {}", e))),
        };
        match outcome {
            Ok(()) => result.ok += 1,
            Err(e) => {
                result.failed += 1;
                result.errors.push(RowError {
                    row: row_num,
                    message: e.to_string(),
                });
            }
        }
    }
    Ok(result)
}

async fn upsert_member(
    pool: &super::credentials::KeyDb,
    row: &MemberRow,
    admin: &str,
) -> Result<(), AppError> {
    if row.employee_id.trim().is_empty() {
        return Err(AppError::BadRequest("employee_id 必填".into()));
    }
    // Require an existing node.
    let node = org::repository::get_node_by_code(pool, row.org_code.trim())
        .await?
        .ok_or_else(|| AppError::BadRequest(format!("org_code '{}' 不存在", row.org_code)))?;

    // Upsert the user.
    let user_id = match user::repository::find_user_by_employee_id(pool, row.employee_id.trim()).await? {
        Some(u) => u.id,
        None => {
            user::service::create_with_budget(
                pool,
                user::model::CreateUserRequest {
                    employee_id: row.employee_id.trim().to_string(),
                    email: row.email.trim().to_string(),
                    name: row.name.trim().to_string(),
                    business_unit: None,
                    department: None,
                    team: None,
                },
                Some(admin),
                None,
                Some(&node.id),
            )
            .await?;
            return Ok(());
        }
    };

    org::repository::add_membership(&pool.pool, &user_id, &node.id).await?;
    Ok(())
}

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
            "CREATE TABLE org_node (id TEXT PRIMARY KEY, code TEXT NOT NULL DEFAULT '', parent_id TEXT, \
             name TEXT NOT NULL DEFAULT '', path TEXT NOT NULL DEFAULT '', depth INTEGER NOT NULL DEFAULT 0, \
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE UNIQUE INDEX unq_org_node_code ON org_node(code) WHERE code != ''",
        ] {
            sqlx::query(stmt).execute(&pool).await.unwrap();
        }
        pool
    }

    #[tokio::test]
    async fn import_builds_tree_and_resolves_parents() {
        let pool = setup().await;
        let csv =
            "code,name,parent_code,tl_employee_id\n研发,研发中心,,\n后端,后端部,研发,\n网关组,网关组,后端,\n";
        let r = import_orgs(&pool, csv.as_bytes()).await.unwrap();
        assert_eq!(r.ok, 3);
        assert_eq!(r.failed, 0);
        let gw = org::repository::get_node_by_code(&pool, "网关组")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(gw.depth, 2);
    }

    #[tokio::test]
    async fn missing_parent_rejected() {
        let pool = setup().await;
        let csv = "code,name,parent_code,tl_employee_id\n后端,后端部,不存在的父,\n";
        let r = import_orgs(&pool, csv.as_bytes()).await.unwrap();
        assert_eq!(r.ok, 0);
        assert_eq!(r.failed, 1);
        assert!(r.errors[0].message.contains("不存在"));
    }

    #[tokio::test]
    async fn reimport_upserts_no_duplicate_and_moves() {
        let pool = setup().await;
        let csv1 = "code,name,parent_code,tl_employee_id\nr,root,,\na,团队A,r,\n";
        import_orgs(&pool, csv1.as_bytes()).await.unwrap();
        // Reimport to rename a and move it from r to the new b.
        let updated_csv = "code,name,parent_code,tl_employee_id\nr,root,,\nb,团队B,r,\na,团队A改名,b,\n";
        let r = import_orgs(&pool, updated_csv.as_bytes()).await.unwrap();
        assert_eq!(r.failed, 0);
        // Exactly three distinct nodes remain.
        let cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM org_node")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(cnt, 3);
        let a = org::repository::get_node_by_code(&pool, "a")
            .await
            .unwrap()
            .unwrap();
        let b = org::repository::get_node_by_code(&pool, "b")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(a.name, "团队A改名");
        assert_eq!(a.parent_id.as_deref(), Some(b.id.as_str())); // Now under b.
        assert_eq!(a.depth, 2);
    }
}
