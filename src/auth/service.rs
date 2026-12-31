use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::AppError;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct JwtClaims {
    pub sub: String,
    pub username: String,
    pub role: String,
    pub iat: i64,
    pub exp: i64,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub user_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent_auth: Option<i64>,
}

const EMPLOYEE_KEY_PREFIX: &str = "sk-tr-";

/// Generate a TokReef employee key with 32 random bytes encoded as 64 hex digits.
/// Returns (sk_plaintext, sk_hash, sk_prefix).
pub fn generate_sk() -> (String, String, String) {
    let mut rng = rand::thread_rng();
    let mut bytes = [0u8; 32];
    rng.fill(&mut bytes);
    let hex_str = hex::encode(bytes);
    let sk_plaintext = format!("{EMPLOYEE_KEY_PREFIX}{hex_str}");
    let sk_hash = hash_sk(&sk_plaintext);
    let sk_prefix = sk_plaintext[..EMPLOYEE_KEY_PREFIX.len() + 6].to_string();
    (sk_plaintext, sk_hash, sk_prefix)
}

/// Hash a secret key using SHA-256, returning the hex digest.
pub fn hash_sk(sk: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(sk.as_bytes());
    hex::encode(hasher.finalize())
}

// Keep auditor tokens separate from administrator and employee tokens.
fn auditor_signing_secret(secret: &str) -> String {
    hash_sk(&format!("tokreef:auditor:{secret}"))
}

/// Create a signed JWT token for an admin user.
pub fn create_jwt(
    version: i64,
    admin_id: &str,
    username: &str,
    role: &str,
    secret: &str,
    expire_hours: i64,
) -> Result<String, AppError> {
    let now = crate::tz::unix_seconds();
    let claims = JwtClaims {
        sub: admin_id.to_string(),
        username: username.to_string(),
        role: role.to_string(),
        iat: now,
        exp: now + expire_hours * 3600,
        user_id: None,
        auth_version: Some(version),
        recent_auth: None,
    };
    let audit_secret = auditor_signing_secret(secret);
    let signing_secret = if role == "auditor" { &audit_secret } else { secret };
    let token = encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(signing_secret.as_bytes()).map_err(|_| AppError::PolicyInvalid)?,
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {}", e)))?;
    Ok(token)
}

/// Create a signed JWT token for a regular user (role="user").
pub fn create_user_jwt(
    user_id: &str,
    user_name: &str,
    version: i64,
    recent_auth: Option<i64>,
    secret: &str,
    expire_hours: i64,
) -> Result<String, AppError> {
    let now = crate::tz::unix_seconds();
    let claims = JwtClaims {
        sub: user_id.to_string(),
        username: user_name.to_string(),
        role: "user".to_string(),
        iat: now,
        exp: now + expire_hours * 3600,
        user_id: Some(user_id.to_string()),
        auth_version: Some(version),
        recent_auth,
    };
    let token = encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()).map_err(|_| AppError::PolicyInvalid)?,
    )
    .map_err(|e| AppError::Internal(format!("JWT encode error: {}", e)))?;
    Ok(token)
}

/// Verify a JWT token and return the claims.
pub fn verify_jwt(token: &str, secret: &str) -> Result<JwtClaims, AppError> {
    if let Ok(data) = decode::<JwtClaims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()).map_err(|_| AppError::PolicyInvalid)?,
        &Validation::new(Algorithm::HS256),
    ) {
        if data.claims.role != "auditor" {
            return Ok(data.claims);
        }
    }
    let audit_secret = auditor_signing_secret(secret);
    let data = decode::<JwtClaims>(
        token,
        &DecodingKey::from_secret(audit_secret.as_bytes()).map_err(|_| AppError::PolicyInvalid)?,
        &Validation::new(Algorithm::HS256),
    )
    .map_err(|_| AppError::Unauthorized("Invalid token".into()))?;
    if data.claims.role != "auditor" {
        return Err(AppError::Unauthorized("Invalid token role".into()));
    }
    Ok(data.claims)
}

/// Hash a password using Argon2id.
pub fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Password hash error: {}", e)))?;
    Ok(hash.to_string())
}

/// Verify a password against an Argon2 hash.
pub fn verify_password(password: &str, hash: &str) -> Result<bool, AppError> {
    let parsed_hash = PasswordHash::new(hash)
        .map_err(|e| AppError::Internal(format!("Password hash parse error: {}", e)))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}
