use super::credentials::KeyDb;
use crate::{
    auth::sso::SsoUserInfo,
    error::AppError,
    user::{
        model::{CreateUserRequest, UserResponse},
        repository::find_user_by_employee_id,
        service::create_user,
    },
};

pub async fn provision_user(
    pool: &KeyDb,
    info: SsoUserInfo,
    default_email_domain: &str,
) -> Result<UserResponse, AppError> {
    if let Some(user) = find_user_by_employee_id(pool, &info.employee_id).await? {
        if !info.email.trim().is_empty() && !info.email.trim().eq_ignore_ascii_case(&user.email) {
            return Err(AppError::Forbidden("Identity binding requires review".into()));
        }
        if !user.is_active {
            return Err(AppError::Forbidden("Account disabled".into()));
        }
        return Ok(UserResponse::from_user(user, None));
    }
    let email = if info.email.trim().is_empty() {
        if default_email_domain.trim().is_empty() {
            return Err(AppError::Internal(
                "sso_exchange.default_email_domain is not configured and SSO returned no email".into(),
            ));
        }
        format!("{}@{}", info.employee_id, default_email_domain)
    } else {
        info.email.clone()
    };
    let name = if info.name.trim().is_empty() {
        info.employee_id.clone()
    } else {
        info.name.clone()
    };

    let req = CreateUserRequest {
        employee_id: info.employee_id.clone(),
        email,
        name,
        business_unit: info.business_unit.clone(),
        department: info.department.clone(),
        team: info.team.clone(),
    };
    let mut resp = create_user(pool, req, None).await?;
    resp.secret_key = None;
    Ok(resp)
}
