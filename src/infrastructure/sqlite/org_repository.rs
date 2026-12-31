use sqlx::SqlitePool;
use uuid::Uuid;

use crate::error::AppError;
use crate::tz;

use crate::org::model::{OrgNode, OrgNodeBrief};

/// For /id1/id2/id3/, depth equals segments minus one or slashes minus two.
fn path_depth(path: &str) -> i64 {
    path.matches('/').count() as i64 - 2
}

pub async fn get_node(pool: &SqlitePool, id: &str) -> Result<Option<OrgNode>, AppError> {
    Ok(
        sqlx::query_as::<_, OrgNode>("SELECT * FROM org_node WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn get_node_by_code(pool: &SqlitePool, code: &str) -> Result<Option<OrgNode>, AppError> {
    Ok(
        sqlx::query_as::<_, OrgNode>("SELECT * FROM org_node WHERE code = ? AND code != ''")
            .bind(code)
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn list_children(pool: &SqlitePool, parent_id: Option<&str>) -> Result<Vec<OrgNode>, AppError> {
    let rows = match parent_id {
        Some(pid) => {
            sqlx::query_as::<_, OrgNode>("SELECT * FROM org_node WHERE parent_id = ? ORDER BY name")
                .bind(pid)
                .fetch_all(pool)
                .await?
        }
        None => {
            sqlx::query_as::<_, OrgNode>("SELECT * FROM org_node WHERE parent_id IS NULL ORDER BY name")
                .fetch_all(pool)
                .await?
        }
    };
    Ok(rows)
}

/// Match a subtree including its root by path prefix.
pub async fn subtree(pool: &SqlitePool, node_id: &str) -> Result<Vec<OrgNode>, AppError> {
    let node = get_node(pool, node_id)
        .await?
        .ok_or_else(|| AppError::NotFound("org node not found".into()))?;
    let pattern = format!("{}%", node.path);
    Ok(
        sqlx::query_as::<_, OrgNode>("SELECT * FROM org_node WHERE path LIKE ? ORDER BY path")
            .bind(pattern)
            .fetch_all(pool)
            .await?,
    )
}

/// Direct members only.
pub async fn members_of_node(
    pool: &SqlitePool,
    node_id: &str,
) -> Result<Vec<crate::org::model::NodeMember>, AppError> {
    Ok(sqlx::query_as::<_, crate::org::model::NodeMember>(
        "SELECT u.id, u.employee_id, u.name, u.email \
         FROM users u JOIN org_membership m ON m.user_id = u.id \
         WHERE m.org_node_id = ? ORDER BY u.employee_id",
    )
    .bind(node_id)
    .fetch_all(pool)
    .await?)
}

/// Search all memberships by employee ID, name or email, one row per membership.
pub async fn list_all_members(
    pool: &SqlitePool,
    search: Option<&str>,
) -> Result<Vec<crate::org::model::OrgMemberRow>, AppError> {
    let kw = search.unwrap_or("").trim();
    let like = format!("%{}%", kw);
    Ok(sqlx::query_as::<_, crate::org::model::OrgMemberRow>(
        "SELECT u.id, u.employee_id, u.name, u.email, \
                n.id AS org_node_id, n.code AS org_node_code, n.name AS org_node_name \
         FROM users u \
         JOIN org_membership m ON m.user_id = u.id \
         JOIN org_node n ON n.id = m.org_node_id \
         WHERE (?1 = '' OR u.employee_id LIKE ?2 OR u.name LIKE ?2 OR u.email LIKE ?2) \
         ORDER BY n.path, u.employee_id",
    )
    .bind(kw)
    .bind(&like)
    .fetch_all(pool)
    .await?)
}

/// Return members and their nodes across all managed subtrees.
/// Use the same partial search as list_all_members.
pub async fn list_manager_members(
    pool: &SqlitePool,
    manager_user_id: &str,
    search: Option<&str>,
) -> Result<Vec<crate::org::model::OrgMemberRow>, AppError> {
    let kw = search.unwrap_or("").trim();
    let like = format!("%{}%", kw);
    Ok(sqlx::query_as::<_, crate::org::model::OrgMemberRow>(
        "SELECT DISTINCT u.id, u.employee_id, u.name, u.email, \
                mn.id AS org_node_id, mn.code AS org_node_code, mn.name AS org_node_name \
         FROM users u \
         JOIN org_membership m ON m.user_id = u.id \
         JOIN org_node mn ON mn.id = m.org_node_id \
         JOIN org_node_manager gm ON gm.user_id = ?1 \
         JOIN org_node tn ON tn.id = gm.org_node_id \
         WHERE mn.path LIKE tn.path || '%' \
           AND (?2 = '' OR u.employee_id LIKE ?3 OR u.name LIKE ?3 OR u.email LIKE ?3) \
         ORDER BY mn.path, u.employee_id",
    )
    .bind(manager_user_id)
    .bind(kw)
    .bind(&like)
    .fetch_all(pool)
    .await?)
}

/// Join org_membership by node path prefix and return distinct user IDs.
pub async fn users_in_subtree(pool: &SqlitePool, node_id: &str) -> Result<Vec<String>, AppError> {
    let node = get_node(pool, node_id)
        .await?
        .ok_or_else(|| AppError::NotFound("org node not found".into()))?;
    let pattern = format!("{}%", node.path);
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT m.user_id FROM org_membership m \
         JOIN org_node n ON n.id = m.org_node_id \
         WHERE n.path LIKE ?",
    )
    .bind(pattern)
    .fetch_all(pool)
    .await?)
}

/// Compute path and depth on creation. A missing parent creates a root.
pub async fn create_node(
    pool: &SqlitePool,
    code: &str,
    name: &str,
    parent_id: Option<&str>,
) -> Result<OrgNode, AppError> {
    let id = Uuid::new_v4().to_string();
    let now = tz::now();

    let (path, depth) = match parent_id {
        Some(pid) => {
            let parent = get_node(pool, pid)
                .await?
                .ok_or_else(|| AppError::BadRequest(format!("parent org node '{}' not found", pid)))?;
            (format!("{}{}/", parent.path, id), parent.depth + 1)
        }
        None => (format!("/{}/", id), 0),
    };

    sqlx::query(
        "INSERT INTO org_node (id, code, parent_id, name, path, depth, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(code)
    .bind(parent_id)
    .bind(name)
    .bind(&path)
    .bind(depth)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_node(pool, &id)
        .await?
        .ok_or_else(|| AppError::Internal("org node missing after insert".into()))
}

/// Reject cycles and recompute subtree paths and depths atomically. None moves to root.
pub async fn move_node(
    pool: &SqlitePool,
    node_id: &str,
    new_parent_id: Option<&str>,
) -> Result<(), AppError> {
    let node = get_node(pool, node_id)
        .await?
        .ok_or_else(|| AppError::NotFound("org node not found".into()))?;

    // Compute the new parent path and check for cycles.
    let new_parent_path = match new_parent_id {
        Some(pid) => {
            if pid == node_id {
                return Err(AppError::BadRequest("cannot move a node under itself".into()));
            }
            let parent = get_node(pool, pid)
                .await?
                .ok_or_else(|| AppError::BadRequest(format!("parent org node '{}' not found", pid)))?;
            // Moving under the node itself or any descendant creates a cycle.
            if parent.path.starts_with(&node.path) {
                return Err(AppError::BadRequest(
                    "cannot move a node under its own descendant".into(),
                ));
            }
            parent.path
        }
        None => "/".to_string(),
    };

    let old_prefix = node.path.clone();
    let new_node_path = format!("{}{}/", new_parent_path, node_id);
    let now = tz::now();

    let descendants = subtree(pool, node_id).await?;

    let mut tx = pool.begin().await?;
    for d in &descendants {
        // Replace the old prefix shared by all descendants.
        let suffix = &d.path[old_prefix.len()..];
        let new_path = format!("{}{}", new_node_path, suffix);
        let new_depth = path_depth(&new_path);
        sqlx::query("UPDATE org_node SET path = ?, depth = ?, updated_at = ? WHERE id = ?")
            .bind(&new_path)
            .bind(new_depth)
            .bind(&now)
            .bind(&d.id)
            .execute(&mut *tx)
            .await?;
    }
    // Only the moved node changes parent_id.
    sqlx::query("UPDATE org_node SET parent_id = ?, updated_at = ? WHERE id = ?")
        .bind(new_parent_id)
        .bind(&now)
        .bind(node_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn update_node_name(pool: &SqlitePool, id: &str, name: &str) -> Result<(), AppError> {
    sqlx::query("UPDATE org_node SET name = ?, updated_at = ? WHERE id = ?")
        .bind(name)
        .bind(tz::now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// Many-to-many node managers

/// Add a manager idempotently.
pub async fn add_manager(pool: &SqlitePool, node_id: &str, user_id: &str) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO org_node_manager (id, org_node_id, user_id, created_at) VALUES (?, ?, ?, ?) \
         ON CONFLICT(org_node_id, user_id) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(node_id)
    .bind(user_id)
    .bind(tz::now())
    .execute(pool)
    .await?;
    Ok(())
}

/// Remove a manager from the node.
pub async fn remove_manager(pool: &SqlitePool, node_id: &str, user_id: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM org_node_manager WHERE org_node_id = ? AND user_id = ?")
        .bind(node_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Return basic details of all node managers.
pub async fn list_node_managers(
    pool: &SqlitePool,
    node_id: &str,
) -> Result<Vec<crate::org::model::NodeMember>, AppError> {
    Ok(sqlx::query_as::<_, crate::org::model::NodeMember>(
        "SELECT u.id, u.employee_id, u.name, u.email \
         FROM users u JOIN org_node_manager gm ON gm.user_id = u.id \
         WHERE gm.org_node_id = ? ORDER BY u.employee_id",
    )
    .bind(node_id)
    .fetch_all(pool)
    .await?)
}

// Memberships

pub async fn add_membership(
    pool: impl sqlx::SqliteExecutor<'_>,
    user_id: &str,
    org_node_id: &str,
) -> Result<(), AppError> {
    // Ignore existing memberships.
    sqlx::query(
        "INSERT INTO org_membership (id, user_id, org_node_id, created_at) VALUES (?, ?, ?, ?) \
         ON CONFLICT(user_id, org_node_id) DO NOTHING",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(user_id)
    .bind(org_node_id)
    .bind(tz::now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn remove_membership(
    pool: impl sqlx::SqliteExecutor<'_>,
    user_id: &str,
    org_node_id: &str,
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM org_membership WHERE user_id = ? AND org_node_id = ?")
        .bind(user_id)
        .bind(org_node_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Order memberships by path for stable ancestor-first display.
pub async fn list_user_nodes(pool: &SqlitePool, user_id: &str) -> Result<Vec<OrgNode>, AppError> {
    Ok(sqlx::query_as::<_, OrgNode>(
        "SELECT n.* FROM org_node n JOIN org_membership m ON m.org_node_id = n.id \
         WHERE m.user_id = ? ORDER BY n.path",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?)
}

/// Return a flat list in parent-first order for selectors.
/// Skip per-node grant queries and quota aggregation.
pub async fn list_all_nodes(pool: &SqlitePool) -> Result<Vec<OrgNode>, AppError> {
    Ok(
        sqlx::query_as::<_, OrgNode>("SELECT * FROM org_node ORDER BY path")
            .fetch_all(pool)
            .await?,
    )
}

/// Batch memberships by user ID in path order to avoid N+1 queries.
/// Omit users without memberships.
pub async fn nodes_for_users(
    pool: &SqlitePool,
    user_ids: &[String],
) -> Result<std::collections::HashMap<String, Vec<OrgNodeBrief>>, AppError> {
    let mut map: std::collections::HashMap<String, Vec<OrgNodeBrief>> = std::collections::HashMap::new();
    if user_ids.is_empty() {
        return Ok(map);
    }

    let mut query=sqlx::QueryBuilder::<sqlx::Sqlite>::new(
      "SELECT m.user_id, n.id, n.code, n.name FROM org_node n JOIN org_membership m ON m.org_node_id=n.id WHERE m.user_id IN (");
    let mut ids = query.separated(", ");
    for id in user_ids {
        ids.push_bind(id);
    }
    query.push(") ORDER BY n.path");
    let rows = query
        .build_query_as::<(String, String, String, String)>()
        .fetch_all(pool)
        .await?;
    for (user_id, id, code, name) in rows {
        map.entry(user_id)
            .or_default()
            .push(OrgNodeBrief { id, code, name });
    }
    Ok(map)
}

/// Check whether the user manages the target or an ancestor.
pub async fn user_manages_node(
    pool: &SqlitePool,
    user_id: &str,
    target_node_id: &str,
) -> Result<bool, AppError> {
    let target = match get_node(pool, target_node_id).await? {
        Some(n) => n,
        None => return Ok(false),
    };
    // A managed path must prefix the target path.
    let mgr_nodes = list_manager_nodes(pool, user_id).await?;
    Ok(mgr_nodes.iter().any(|n| target.path.starts_with(&n.path)))
}

/// Return all managed subtrees including roots for the manager quota tree.
pub async fn list_manager_subtree_nodes(pool: &SqlitePool, user_id: &str) -> Result<Vec<OrgNode>, AppError> {
    Ok(sqlx::query_as::<_, OrgNode>(
        "SELECT DISTINCT n.* FROM org_node n \
         JOIN org_node_manager gm ON gm.user_id = ?1 \
         JOIN org_node tn ON tn.id = gm.org_node_id \
         WHERE n.path LIKE tn.path || '%' ORDER BY n.path",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?)
}

/// Nodes managed directly by this employee.
pub async fn list_manager_nodes(pool: &SqlitePool, user_id: &str) -> Result<Vec<OrgNode>, AppError> {
    Ok(sqlx::query_as::<_, OrgNode>(
        "SELECT n.* FROM org_node n JOIN org_node_manager gm ON gm.org_node_id = n.id \
         WHERE gm.user_id = ? ORDER BY n.path",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?)
}

/// A manager can manage a user with any membership in a managed subtree.
pub async fn manager_can_manage_user(
    pool: &SqlitePool,
    manager_user_id: &str,
    target_user_id: &str,
) -> Result<bool, AppError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM org_membership m \
         JOIN org_node mn ON mn.id = m.org_node_id \
         JOIN org_node_manager gm ON gm.user_id = ?1 \
         JOIN org_node tn ON tn.id = gm.org_node_id \
         WHERE m.user_id = ?2 AND mn.path LIKE tn.path || '%'",
    )
    .bind(manager_user_id)
    .bind(target_user_id)
    .fetch_one(pool)
    .await?;
    Ok(n > 0)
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
        // Create only the required tables. Foreign keys are disabled so users can be omitted.
        for stmt in [
            "CREATE TABLE org_node (id TEXT PRIMARY KEY, code TEXT NOT NULL DEFAULT '', parent_id TEXT, \
             name TEXT NOT NULL DEFAULT '', path TEXT NOT NULL DEFAULT '', depth INTEGER NOT NULL DEFAULT 0, \
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE TABLE org_membership (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, org_node_id TEXT NOT NULL, \
             created_at TEXT NOT NULL, UNIQUE(user_id, org_node_id))",
            "CREATE TABLE org_node_manager (id TEXT PRIMARY KEY, org_node_id TEXT NOT NULL, user_id TEXT NOT NULL, \
             created_at TEXT NOT NULL, UNIQUE(org_node_id, user_id))",
        ] {
            sqlx::query(stmt).execute(&pool).await.unwrap();
        }
        pool
    }

    #[tokio::test]
    async fn create_tree_sets_path_and_depth() {
        let pool = setup().await;
        let root = create_node(&pool, "root", "研发", None).await.unwrap();
        assert_eq!(root.depth, 0);
        assert_eq!(root.path, format!("/{}/", root.id));

        let backend = create_node(&pool, "be", "后端", Some(&root.id)).await.unwrap();
        assert_eq!(backend.depth, 1);
        assert_eq!(backend.path, format!("/{}/{}/", root.id, backend.id));

        let gw = create_node(&pool, "gw", "网关组", Some(&backend.id))
            .await
            .unwrap();
        assert_eq!(gw.depth, 2);
    }

    #[tokio::test]
    async fn subtree_returns_descendants() {
        let pool = setup().await;
        let root = create_node(&pool, "r", "r", None).await.unwrap();
        let a = create_node(&pool, "a", "a", Some(&root.id)).await.unwrap();
        let b = create_node(&pool, "b", "b", Some(&a.id)).await.unwrap();
        let _sibling = create_node(&pool, "s", "s", Some(&root.id)).await.unwrap();

        let sub = subtree(&pool, &a.id).await.unwrap();
        let ids: Vec<_> = sub.iter().map(|n| n.id.clone()).collect();
        assert!(ids.contains(&a.id) && ids.contains(&b.id));
        assert_eq!(ids.len(), 2); // Include a and b only.
    }

    #[tokio::test]
    async fn move_node_rewrites_subtree_paths() {
        let pool = setup().await;
        let root = create_node(&pool, "r", "r", None).await.unwrap();
        let a = create_node(&pool, "a", "a", Some(&root.id)).await.unwrap();
        let b = create_node(&pool, "b", "b", Some(&a.id)).await.unwrap();
        let c = create_node(&pool, "c", "c", Some(&root.id)).await.unwrap();

        // Move a and its child b under c.
        move_node(&pool, &a.id, Some(&c.id)).await.unwrap();

        let a2 = get_node(&pool, &a.id).await.unwrap().unwrap();
        let b2 = get_node(&pool, &b.id).await.unwrap().unwrap();
        // The new path is /root/c/a/.
        assert_eq!(a2.parent_id.as_deref(), Some(c.id.as_str()));
        assert_eq!(a2.path, format!("/{}/{}/{}/", root.id, c.id, a.id));
        assert_eq!(a2.depth, 2);
        // Update b's depth and path to /root/c/a/b/.
        assert_eq!(b2.path, format!("/{}/{}/{}/{}/", root.id, c.id, a.id, b.id));
        assert_eq!(b2.depth, 3);
    }

    #[tokio::test]
    async fn move_under_own_descendant_is_rejected() {
        let pool = setup().await;
        let root = create_node(&pool, "r", "r", None).await.unwrap();
        let a = create_node(&pool, "a", "a", Some(&root.id)).await.unwrap();
        let b = create_node(&pool, "b", "b", Some(&a.id)).await.unwrap();

        // Reject moving a under its child b.
        let err = move_node(&pool, &a.id, Some(&b.id)).await;
        assert!(err.is_err());
        // Reject moving a under itself.
        assert!(move_node(&pool, &a.id, Some(&a.id)).await.is_err());
    }

    #[tokio::test]
    async fn membership_and_tl_authz() {
        let pool = setup().await;
        let root = create_node(&pool, "r", "r", None).await.unwrap();
        let a = create_node(&pool, "a", "a", Some(&root.id)).await.unwrap();
        // Assign mgr_root to root via org_node_manager.
        add_manager(&pool, &root.id, "mgr_root").await.unwrap();

        add_membership(&pool, "u1", &a.id).await.unwrap();
        add_membership(&pool, "u1", &a.id).await.unwrap(); // Idempotent.
        let nodes = list_user_nodes(&pool, "u1").await.unwrap();
        assert_eq!(nodes.len(), 1);

        // Order multiple memberships by path, ancestors first.
        add_membership(&pool, "u1", &root.id).await.unwrap();
        let nodes = list_user_nodes(&pool, "u1").await.unwrap();
        assert_eq!(
            nodes.iter().map(|n| n.code.as_str()).collect::<Vec<_>>(),
            vec!["r", "a"]
        );

        // Batch results must match individual lookups and omit nonmembers.
        let map = nodes_for_users(&pool, &["u1".to_string(), "u_none".to_string()])
            .await
            .unwrap();
        assert_eq!(
            map["u1"].iter().map(|n| n.code.as_str()).collect::<Vec<_>>(),
            vec!["r", "a"]
        );
        assert!(!map.contains_key("u_none"));

        // The root manager controls the entire subtree including a.
        assert!(user_manages_node(&pool, "mgr_root", &a.id).await.unwrap());
        // Unrelated users have no access.
        assert!(!user_manages_node(&pool, "someone", &a.id).await.unwrap());
    }
}
