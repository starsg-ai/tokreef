use crate::{error::AppError, user::model::UserResponse};

pub struct Envelope {
    pub ciphertext: String,
    pub version: i64,
    pub format: i64,
}

/// The provider owns its key material. A KMS adapter can seal/open without exporting it.
pub trait KeyProtector: Send + Sync {
    fn version(&self) -> i64;
    fn seal(&self, employee: &str, id: &str, plaintext: &str) -> Result<Envelope, AppError>;
    fn open(&self, employee: &str, id: &str, envelope: &Envelope) -> Result<String, AppError>;
}

#[derive(Clone, Copy)]
pub enum Change {
    Rotate,
    Revoke,
    Disable,
    Enable,
}
impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rotate => "rotate_key",
            Self::Revoke => "revoke_key",
            Self::Disable => "deactivate_user",
            Self::Enable => "activate_user",
        }
    }
}

#[async_trait::async_trait]
pub trait Credentials: Send + Sync {
    async fn denied(&self, user: &str) -> Result<(), AppError>;
    async fn has_key(&self, user: &str) -> Result<bool, AppError>;
    async fn authenticate(&self, digest: &str) -> Result<Option<(String, i64)>, AppError>;
    async fn version(&self, user: &str) -> Result<i64, AppError>;
    async fn change(
        &self,
        admin: &str,
        user: &str,
        expected: i64,
        action: Change,
    ) -> Result<UserResponse, AppError>;
    async fn reveal(&self, user: &str, version: i64, reason: &str) -> Result<String, AppError>;
    async fn download(&self, admin: &str, batch: &str) -> Result<String, AppError>;
}
