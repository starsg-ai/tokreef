use sqlx::SqlitePool;
use uuid::Uuid;

use super::credentials::{audit, issue, KeyDb};
use crate::error::AppError;
use crate::tz;

use crate::user::model::*;
use crate::user::repository;

// ---------------------------------------------------------------------------
// Create user
// ---------------------------------------------------------------------------

/// Provision an identity. No budget is granted implicitly.
/// Returns the user response with the one-time plaintext SK.
pub async fn create_user(
    pool: &KeyDb,
    req: CreateUserRequest,
    actor: Option<&str>,
) -> Result<UserResponse, AppError> {
    create_with_budget(pool, req, actor, None, None).await
}

pub async fn create_with_budget(
    pool: &KeyDb,
    req: CreateUserRequest,
    actor: Option<&str>,
    opening: Option<&crate::application::budget::Opening>,
    membership: Option<&str>,
) -> Result<UserResponse, AppError> {
    // Validate required fields
    if req.employee_id.trim().is_empty() {
        return Err(AppError::BadRequest("employee_id is required".into()));
    }
    if req.email.trim().is_empty() {
        return Err(AppError::BadRequest("email is required".into()));
    }
    if req.name.trim().is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }

    // Uniqueness checks
    if repository::find_user_by_employee_id(pool, &req.employee_id)
        .await?
        .is_some()
    {
        return Err(AppError::Conflict(format!(
            "employee_id '{}' already exists",
            req.employee_id
        )));
    }
    if repository::find_user_by_email(pool, &req.email).await?.is_some() {
        return Err(AppError::Conflict(format!(
            "email '{}' already exists",
            req.email
        )));
    }

    let now = tz::now();
    let user_id = Uuid::new_v4().to_string();

    let user = User {
        id: user_id.clone(),
        employee_id: req.employee_id,
        email: req.email,
        name: req.name,
        business_unit: req.business_unit,
        department: req.department,
        team: req.team,
        is_active: true,
        auth_version: 1,
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    let (_, sk_plaintext, sk_prefix) =
        register(pool, &user, actor, "create_user", opening, membership).await?;
    let mut resp = UserResponse::from_user(user, Some(sk_prefix));
    resp.secret_key = Some(sk_plaintext);
    Ok(resp)
}

// ---------------------------------------------------------------------------
// Get user detail
// ---------------------------------------------------------------------------

pub async fn get_user_detail(pool: &SqlitePool, id: &str) -> Result<UserResponse, AppError> {
    let user = repository::find_user_by_id(pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("User '{}' not found", id)))?;

    let sk_prefix = repository::find_active_sk_prefix(pool, id).await?;

    let mut resp = UserResponse::from_user(user, sk_prefix);
    resp.org_nodes = crate::org::repository::list_user_nodes(pool, id)
        .await?
        .into_iter()
        .map(|n| crate::org::model::OrgNodeBrief {
            id: n.id,
            code: n.code,
            name: n.name,
        })
        .collect();
    resp.quota = Some(super::quota_service::summary(pool, id).await?);
    Ok(resp)
}

// ---------------------------------------------------------------------------
// List users
// ---------------------------------------------------------------------------

pub async fn list_users(pool: &SqlitePool, query: UserListQuery) -> Result<UserListResponse, AppError> {
    let page = query.page;
    let page_size = query.page_size;
    let (users, total) = repository::list_users(pool, &query).await?;

    // Batch membership lookups to avoid per-row queries.
    let user_ids: Vec<String> = users.iter().map(|u| u.id.clone()).collect();
    let mut nodes_by_user = crate::org::repository::nodes_for_users(pool, &user_ids).await?;

    let mut user_responses = Vec::with_capacity(users.len());
    for user in users {
        let sk_prefix = repository::find_active_sk_prefix(pool, &user.id).await?;
        let org_nodes = nodes_by_user.remove(&user.id).unwrap_or_default();
        let mut resp = UserResponse::from_user(user, sk_prefix);
        resp.org_nodes = org_nodes;
        user_responses.push(resp);
    }

    Ok(UserListResponse {
        users: user_responses,
        total,
        page,
        page_size,
    })
}

// ---------------------------------------------------------------------------
// Update user
// ---------------------------------------------------------------------------

pub async fn update_user(
    pool: &SqlitePool,
    id: &str,
    req: UpdateUserRequest,
) -> Result<UserResponse, AppError> {
    // Ensure user exists
    let _ = repository::find_user_by_id(pool, id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("User '{}' not found", id)))?;

    let now = tz::now();
    repository::update_user(
        pool,
        id,
        req.name.as_deref(),
        req.business_unit.as_deref(),
        req.department.as_deref(),
        req.team.as_deref(),
        &now,
    )
    .await?;

    get_user_detail(pool, id).await
}

// ---------------------------------------------------------------------------
async fn register(
    db: &KeyDb,
    user: &User,
    admin: Option<&str>,
    action: &str,
    opening: Option<&crate::application::budget::Opening>,
    membership: Option<&str>,
) -> Result<(String, String, String), AppError> {
    let mut tx = db.pool.begin().await?;
    repository::insert_user(&mut tx, user).await?;
    let key = issue(&mut tx, db.provider.as_ref(), &user.id).await?;
    if let Some(org) = membership {
        sqlx::query("INSERT INTO org_membership(id,user_id,org_node_id,created_at) VALUES(?,?,?,?)")
            .bind(Uuid::new_v4().to_string())
            .bind(&user.id)
            .bind(org)
            .bind(&user.created_at)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(open) = opening {
        let admin = admin.ok_or_else(|| AppError::Forbidden("Administrator required".into()))?;
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM admin_users WHERE id=? AND role='super_admin' AND is_active=1)",
        )
        .bind(admin)
        .fetch_one(&mut *tx)
        .await?;
        if !allowed {
            return Err(AppError::Forbidden("Super administrator required".into()));
        }
        if open.amount_microcents <= 0 || open.models.is_empty() {
            return Err(AppError::BadRequest(
                "Select a positive budget and at least one enabled model".into(),
            ));
        }
        for model in &open.models {
            let added=sqlx::query("INSERT INTO user_model_access(id,user_id,model,created_at)
                SELECT ?,?,model_name,? FROM model_configs WHERE model_name=? AND is_enabled=1 ON CONFLICT(user_id,model) DO NOTHING")
                .bind(Uuid::new_v4().to_string()).bind(&user.id).bind(&user.created_at).bind(model).execute(&mut *tx).await?;
            if added.rows_affected() != 1 {
                return Err(AppError::Conflict("Model disabled, missing or repeated".into()));
            }
        }
        super::grant_repository::insert_grant(
            &mut *tx,
            "user",
            &user.id,
            None,
            open.amount_microcents,
            "recurring",
            None,
            None,
            100,
            "direct",
            "base",
        )
        .await?;
        let info = serde_json::json!({"amount_microcents":open.amount_microcents,"models":open.models,"source":"direct"});
        sqlx::query("INSERT INTO admin_audit_log(id,admin_user_id,action,target_type,target_id,details,created_at) VALUES(?,?,'open_budget','user',?,?,?)").bind(Uuid::new_v4().to_string()).bind(admin).bind(&user.id).bind(info.to_string()).bind(tz::now()).execute(&mut *tx).await?;
    }
    audit(
        &mut tx,
        admin,
        action,
        &user.id,
        if admin.is_some() { "admin" } else { "sso" },
    )
    .await?;
    tx.commit().await?;
    Ok(key)
}

// CSV Import
// ---------------------------------------------------------------------------

/// Parse a CSV string, create users row by row, return batch result + result CSV content.
pub async fn import_users_from_csv(
    pool: &KeyDb,
    admin_id: &str,
    file_name: &str,
    csv_data: &[u8],
) -> Result<(BatchImportResult, String), AppError> {
    import_with_budget(pool, admin_id, file_name, csv_data, None).await
}
pub async fn import_with_budget(
    pool: &KeyDb,
    admin_id: &str,
    file_name: &str,
    csv_data: &[u8],
    opening: Option<&crate::application::budget::Opening>,
) -> Result<(BatchImportResult, String), AppError> {
    let batch_id = Uuid::new_v4().to_string();
    let now = tz::now();
    let expires_at = tz::now_plus_hours(24);

    // Insert initial batch record
    let batch = BatchImport {
        id: batch_id.clone(),
        admin_user_id: admin_id.to_string(),
        file_name: file_name.to_string(),
        total_rows: 0,
        success_count: 0,
        skipped_count: 0,
        failed_count: 0,
        result_csv: None,
        result_expires_at: Some(expires_at.clone()),
        status: "processing".to_string(),
        created_at: now.clone(),
    };
    repository::insert_batch_import(pool, &batch).await?;

    // Strip UTF-8 BOM if present
    let csv_str = if csv_data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        std::str::from_utf8(&csv_data[3..])
            .map_err(|_| AppError::BadRequest("CSV is not valid UTF-8".into()))?
    } else {
        std::str::from_utf8(csv_data).map_err(|_| AppError::BadRequest("CSV is not valid UTF-8".into()))?
    };

    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(csv_str.as_bytes());

    // Validate headers
    let headers = rdr
        .headers()
        .map_err(|e| AppError::BadRequest(format!("Invalid CSV header: {}", e)))?
        .clone();

    let col_employee_id = headers.iter().position(|h| h.trim() == "employee_id");
    let col_name = headers.iter().position(|h| h.trim() == "name");
    let col_email = headers.iter().position(|h| h.trim() == "email");
    let col_bu = headers.iter().position(|h| h.trim() == "business_unit");
    let col_dept = headers.iter().position(|h| h.trim() == "department");
    let col_team = headers.iter().position(|h| h.trim() == "team");

    if col_employee_id.is_none() || col_name.is_none() || col_email.is_none() {
        return Err(AppError::BadRequest(
            "CSV must contain columns: employee_id, name, email".into(),
        ));
    }
    let col_employee_id = col_employee_id.unwrap();
    let col_name = col_name.unwrap();
    let col_email = col_email.unwrap();

    let mut result_rows: Vec<String> = Vec::new();
    result_rows
        .push("employee_id,name,email,business_unit,department,team,status,secret_key,error".to_string());

    let mut total: i64 = 0;
    let mut success: i64 = 0;
    let mut skipped: i64 = 0;
    let mut failed: i64 = 0;
    let mut refs = Vec::new();

    for record in rdr.records() {
        let record = match record {
            Ok(r) => r,
            Err(e) => {
                failed += 1;
                total += 1;
                result_rows.push(format!(",,,,,,failed,,\"CSV parse error: {}\"", e));
                continue;
            }
        };

        total += 1;
        if total > 1000 {
            failed += 1;
            result_rows.push(",,,,,,failed,,\"Exceeded 1000 row limit\"".to_string());
            continue;
        }

        let employee_id = record.get(col_employee_id).unwrap_or("").trim().to_string();
        let name_val = record.get(col_name).unwrap_or("").trim().to_string();
        let email_val = record.get(col_email).unwrap_or("").trim().to_string();
        let bu = col_bu
            .and_then(|i| record.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let dept = col_dept
            .and_then(|i| record.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let team_val = col_team
            .and_then(|i| record.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let csv_row_prefix = format!(
            "{},{},{},{},{},{}",
            csv_escape(&employee_id),
            csv_escape(&name_val),
            csv_escape(&email_val),
            csv_escape(bu.as_deref().unwrap_or("")),
            csv_escape(dept.as_deref().unwrap_or("")),
            csv_escape(team_val.as_deref().unwrap_or("")),
        );

        // Validate required fields
        if employee_id.is_empty() || name_val.is_empty() || email_val.is_empty() {
            failed += 1;
            result_rows.push(format!(
                "{},failed,,\"Missing required field (employee_id, name, or email)\"",
                csv_row_prefix
            ));
            continue;
        }

        // Uniqueness: skip if already exists
        if repository::find_user_by_employee_id(pool, &employee_id)
            .await?
            .is_some()
        {
            skipped += 1;
            result_rows.push(format!(
                "{},skipped,,\"employee_id already exists\"",
                csv_row_prefix
            ));
            continue;
        }
        if repository::find_user_by_email(pool, &email_val).await?.is_some() {
            skipped += 1;
            result_rows.push(format!("{},skipped,,\"email already exists\"", csv_row_prefix));
            continue;
        }

        // Create user
        let ts = tz::now();
        let user_id = Uuid::new_v4().to_string();
        let user = User {
            id: user_id.clone(),
            employee_id: employee_id.clone(),
            email: email_val.clone(),
            name: name_val.clone(),
            business_unit: bu.clone(),
            department: dept.clone(),
            team: team_val.clone(),
            is_active: true,
            auth_version: 1,
            created_at: ts.clone(),
            updated_at: ts.clone(),
        };

        match register(pool, &user, Some(admin_id), "import_user", opening, None).await {
            Ok((kid, _, _)) => {
                refs.push((result_rows.len() - 1, user_id, kid));
                success += 1;
                result_rows.push(format!("{},success,,", csv_row_prefix));
            }
            Err(_) => {
                failed += 1;
                result_rows.push(format!("{},failed,,Registration failed", csv_row_prefix));
            }
        }
    }

    let result_csv_content = result_rows.join("\n");

    // Update batch record
    repository::update_batch_import(
        pool,
        &batch_id,
        success,
        skipped,
        failed,
        &result_csv_content,
        &serde_json::to_string(&refs).map_err(|_| AppError::Internal("Batch mapping failed".into()))?,
        &expires_at,
        "completed",
    )
    .await?;

    Ok((
        BatchImportResult {
            batch_id,
            total,
            success,
            skipped,
            failed,
        },
        result_csv_content,
    ))
}

// ---------------------------------------------------------------------------
// Get batch result
// ---------------------------------------------------------------------------

pub async fn get_batch_result(pool: &SqlitePool, batch_id: &str) -> Result<(String, String), AppError> {
    let batch = repository::find_batch_import(pool, batch_id)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("Batch '{}' not found", batch_id)))?;

    // Check expiry
    if let Some(ref expires_at) = batch.result_expires_at {
        let now = tz::now();
        if now >= *expires_at {
            return Err(AppError::BadRequest("Import result has expired (24h).".into()));
        }
    }

    let csv_content = batch
        .result_csv
        .ok_or_else(|| AppError::NotFound("Result CSV not available".into()))?;

    Ok((batch.file_name, csv_content))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Escape a value for CSV output. Wraps in quotes if it contains commas, quotes, or newlines.
fn csv_escape(s: &str) -> String {
    let s = crate::billing::csv_text(s);
    if s.contains(',') || s.contains('"') || s.contains(['\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}
