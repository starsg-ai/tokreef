use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SENSITIVE_MASK: &str = "••••••••";

#[derive(Debug, Deserialize, Serialize, Clone, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub database: DatabaseConfig,
    #[serde(default)]
    pub upstream: UpstreamConfig,
    #[serde(default)]
    pub claude_upstream: Option<ClaudeUpstreamConfig>,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub security: SecurityConfig,
    #[serde(default)]
    pub review: crate::domains::review::ReviewConfig,
    #[serde(default)]
    pub pricing: PricingConfig,
    #[serde(default)]
    pub quota: QuotaConfig,
    #[serde(default)]
    pub observability: ObservabilityConfig,
    #[serde(default)]
    pub storage: StorageConfig,
    #[serde(default)]
    pub sso: SsoConfig,
    #[serde(default)]
    pub sso_exchange: SsoExchangeConfig,
    /// Resolved config file path (not from TOML, set at load time).
    #[serde(skip)]
    pub config_file_path: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ServerConfig {
    pub proxy_addr: String,
    pub admin_addr: String,
    #[serde(default = "default_timezone")]
    pub timezone: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            proxy_addr: "127.0.0.1:8080".to_string(),
            admin_addr: "127.0.0.1:8081".to_string(),
            timezone: "Asia/Shanghai".to_string(),
        }
    }
}

fn default_timezone() -> String {
    "Asia/Shanghai".to_string()
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct DatabaseConfig {
    pub path: String,
    pub max_read_connections: u32,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            path: "/data/tokreef.db".to_string(),
            max_read_connections: 4,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct UpstreamConfig {
    pub base_url: String,
    pub api_key: String,
    pub timeout_secs: u64,
}

impl Default for UpstreamConfig {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            api_key: String::new(),
            timeout_secs: 120,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct ClaudeUpstreamConfig {
    pub base_url: String,
    pub api_key: String,
    #[serde(default = "default_claude_auth_type")]
    pub auth_type: String,
    #[serde(default = "default_claude_timeout")]
    pub timeout_secs: u64,
    #[serde(default = "default_anthropic_version")]
    pub anthropic_version: String,
}

fn default_claude_auth_type() -> String {
    "x-api-key".to_string()
}

fn default_claude_timeout() -> u64 {
    300
}

fn default_anthropic_version() -> String {
    "2023-06-01".to_string()
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct AuthConfig {
    pub jwt_secret: String,
    pub jwt_expire_hours: i64,
    pub init_admin_username: String,
    pub init_admin_password: String,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            jwt_secret: hex::encode(rand::random::<[u8; 32]>()),
            jwt_expire_hours: 24,
            init_admin_username: "admin".to_string(),
            init_admin_password: hex::encode(rand::random::<[u8; 16]>()),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct PricingConfig {
    pub base_input_price_per_million_cents: i64,
    pub base_output_price_per_million_cents: i64,
}

impl Default for PricingConfig {
    fn default() -> Self {
        Self {
            base_input_price_per_million_cents: 100,
            base_output_price_per_million_cents: 500,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct QuotaConfig {
    pub default_monthly_microcents: i64,
    pub reset_day_of_month: u32,
}

impl Default for QuotaConfig {
    fn default() -> Self {
        Self {
            // micro-cents (column/field name is previous "cents"): 50_000 cents = $500
            default_monthly_microcents: 50_000 * 1_000_000,
            reset_day_of_month: 1,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct ObservabilityConfig {
    pub request_logging_enabled: bool,
    pub debug_mode: bool,
    pub first_message_max_chars: usize,
    pub error_detail_max_chars: usize,
    pub logging: LoggingConfig,
}

impl Default for ObservabilityConfig {
    fn default() -> Self {
        Self {
            request_logging_enabled: false,
            debug_mode: false,
            first_message_max_chars: 200,
            error_detail_max_chars: 500,
            logging: LoggingConfig::default(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct LoggingConfig {
    pub dir: String,
    pub level: String,
    pub format: String,
    pub retention_days: u32,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            dir: "/data/logs".to_string(),
            level: "info".to_string(),
            format: "json".to_string(),
            retention_days: 14,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct StorageConfig {
    #[serde(default)]
    pub retention: RetentionConfig,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            retention: RetentionConfig::default(),
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct RetentionConfig {
    pub request_logs_days: u32,
    pub audit_log_days: u32,
    pub cleanup_hour: u32,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            request_logs_days: 7,
            audit_log_days: 90,
            cleanup_hour: 3,
        }
    }
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SsoConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_header_name")]
    pub header_name: String,
    #[serde(default)]
    pub login_url: String,
    /// Customer SSO logout endpoint: clears the SSO cookie and lands on the
    /// customer login page. Web logout redirects here when configured.
    #[serde(default)]
    pub logout_url: String,
    /// HTTP method the frontend uses to invoke logout_url: "get" | "post".
    #[serde(default = "default_logout_method")]
    pub logout_method: String,
    /// Whether the customer logout endpoint redirects (302) by itself. true =
    /// hand the whole page to logout_url and let the customer land the user;
    /// false = call the endpoint via XHR to clear the cookie, then the
    /// frontend navigates to logout_return_url itself.
    #[serde(default = "default_logout_redirect")]
    pub logout_redirect: bool,
    /// Where the frontend lands the user after an XHR logout
    /// (logout_redirect = false). Defaults to "/login".
    #[serde(default = "default_logout_return_url")]
    pub logout_return_url: String,
    /// Whether SSO-established sessions show a logout button (admin/apikey
    /// sessions always do).
    #[serde(default = "default_logout_button")]
    pub logout_button: bool,
}

impl Default for SsoConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            header_name: "X-Employee-Id".to_string(),
            login_url: String::new(),
            logout_url: String::new(),
            logout_method: default_logout_method(),
            logout_redirect: true,
            logout_return_url: default_logout_return_url(),
            logout_button: true,
        }
    }
}

fn default_logout_method() -> String {
    "get".to_string()
}

fn default_logout_redirect() -> bool {
    true
}

fn default_logout_return_url() -> String {
    "/login".to_string()
}

fn default_logout_button() -> bool {
    true
}

fn default_header_name() -> String {
    "X-Employee-Id".to_string()
}

/// Config for the customer SSO "token → API-Key" exchange endpoint.
/// Distinct from `SsoConfig` (header-trust `/sso/login`): this drives an
/// outbound call to the customer's SSO service to resolve user info.
#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct SsoExchangeConfig {
    #[serde(default)]
    pub enabled: bool,
    /// Customer SSO endpoint the gateway calls to resolve user info from the token.
    #[serde(default)]
    pub exchange_url: String,
    /// Whitelist of request header names forwarded to the customer SSO (only these).
    #[serde(default = "default_forward_headers")]
    pub forward_headers: Vec<String>,
    #[serde(default = "default_exchange_timeout")]
    pub timeout_secs: u64,
    /// Fallback email domain when the SSO user info omits `email`
    /// (synthesized as `<employee_id>@<domain>`).
    #[serde(default)]
    pub default_email_domain: String,
}

impl Default for SsoExchangeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            exchange_url: String::new(),
            forward_headers: default_forward_headers(),
            timeout_secs: default_exchange_timeout(),
            default_email_domain: String::new(),
        }
    }
}

fn default_forward_headers() -> Vec<String> {
    vec!["Authorization".to_string()]
}

fn default_exchange_timeout() -> u64 {
    5
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
pub struct SecurityConfig {
    pub anti_distillation_enabled: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self { anti_distillation_enabled: true }
    }
}

// --- System config API types ---

#[derive(Debug, Serialize)]
pub struct SystemConfigResponse {
    pub review: crate::domains::review::ReviewConfig,
    pub review_defaults: serde_json::Value,
    pub upstream: UpstreamConfig,
    pub claude_upstream: Option<ClaudeUpstreamConfig>,
    pub auth: AuthConfigView,
    pub security: SecurityConfig,
    pub sso: SsoConfig,
    pub sso_exchange: SsoExchangeConfig,
    pub observability: ObservabilityConfig,
    pub storage: StorageConfig,
    pub server: ServerConfigView,
    pub database: DatabaseConfig,
}

#[derive(Debug, Serialize)]
pub struct ServerConfigView {
    pub proxy_addr: String,
    pub admin_addr: String,
    pub timezone: String,
}

#[derive(Debug, Serialize)]
pub struct AuthConfigView {
    pub jwt_secret: String,
    pub jwt_expire_hours: i64,
}

#[derive(Debug, Deserialize)]
pub struct SystemConfigUpdateRequest {
    pub review: Option<crate::domains::review::ReviewConfig>,
    pub upstream: Option<UpstreamConfig>,
    pub claude_upstream: Option<ClaudeUpstreamConfig>,
    pub auth: Option<AuthConfigUpdate>,
    pub security: Option<SecurityConfig>,
    pub sso: Option<SsoConfig>,
    pub sso_exchange: Option<SsoExchangeConfig>,
    pub observability: Option<ObservabilityConfig>,
    pub storage: Option<StorageConfig>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AuthConfigUpdate {
    pub jwt_secret: String,
    pub jwt_expire_hours: i64,
}

impl AppConfig {
    /// Load the configuration, generating a default file on first start.
    pub fn load(config_path: Option<&str>) -> anyhow::Result<Self> {
        Self::read(Self::resolve_config_path(config_path, true)?)
    }

    /// For maintenance commands, which must never create a new installation.
    pub fn load_existing(config_path: Option<&str>) -> anyhow::Result<Self> {
        Self::read(Self::resolve_config_path(config_path, false)?)
    }

    fn read(path: String) -> anyhow::Result<Self> {
        eprintln!("Loading config from: {}", path);

        let cfg = config::Config::builder()
            .add_source(
                config::File::from(Path::new(&path))
                    .format(config::FileFormat::Toml)
                    .required(true),
            )
            // Parser diagnostics can include the original line, including credentials.
            .build()
            .map_err(|_| anyhow::anyhow!("Cannot read or parse configuration file"))?;
        anyhow::ensure!(
            cfg.get::<config::Value>("quota.default_monthly_limit_cents")
                .is_err(),
            "Set quota.default_monthly_microcents explicitly in the new configuration"
        );
        let mut app: AppConfig = cfg
            .try_deserialize()
            .map_err(|_| anyhow::anyhow!("Invalid configuration fields"))?;
        use crate::infrastructure::settings::{private_file, secret_file};
        private_file(Path::new(&path))?;
        if let Some(v) = secret_file("TOKREEF_UPSTREAM_KEY_FILE")? {
            app.upstream.api_key = v;
        }
        if let Some(v) = secret_file("TOKREEF_CLAUDE_KEY_FILE")? {
            app.claude_upstream
                .as_mut()
                .ok_or_else(|| anyhow::anyhow!("Claude upstream not configured"))?
                .api_key = v;
        }
        if let Some(v) = secret_file("TOKREEF_JWT_SECRET_FILE")? {
            app.auth.jwt_secret = v;
        }
        anyhow::ensure!(
            app.auth.jwt_secret.len() >= 32,
            "JWT secret must be at least 32 bytes"
        );
        crate::application::review::config::prepare(
            &crate::infrastructure::upstream::review::HttpReviewer,
            &mut app.review,
            &Default::default(),
        )?;
        if app.review.mode != crate::domains::review::Mode::Rules {
            crate::application::review::config::resolved(&app.review, &app.upstream)?;
        }
        app.config_file_path = path;
        Ok(app)
    }

    /// Resolve which config file to use:
    /// 1. `--config <path>` → use it (error if not found)
    /// 2. `/data/config.toml` exists → use it (Docker default)
    /// 3. `./config.toml` exists → use it (local default)
    /// 4. None found → generate default `./config.toml`
    fn resolve_config_path(explicit: Option<&str>, generate: bool) -> anyhow::Result<String> {
        if let Some(p) = explicit {
            if Path::new(p).exists() {
                return Ok(p.to_string());
            }
            anyhow::bail!("Config file not found: {}", p);
        }
        // Check default locations in order
        for candidate in &["/data/config.toml", "config.toml", "config/local.toml"] {
            if Path::new(candidate).exists() {
                return Ok(candidate.to_string());
            }
        }
        anyhow::ensure!(generate, "No configuration file found. Supply --config");
        // Generate default config in current directory
        let mut default_cfg = AppConfig::default();
        if std::env::var("TOKREEF_CONTAINER").as_deref() == Ok("1") {
            default_cfg.server.proxy_addr = "0.0.0.0:8080".into();
            default_cfg.server.admin_addr = "0.0.0.0:8081".into();
        } else {
            default_cfg.database.path = "data/tokreef.db".into();
            default_cfg.observability.logging.dir = "data/logs".into();
            default_cfg.server.proxy_addr = "127.0.0.1:8080".into();
            default_cfg.server.admin_addr = "127.0.0.1:8081".into();
        }
        let toml_str = toml::to_string_pretty(&default_cfg)?;
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open("config.toml")?.write_all(toml_str.as_bytes())?;
        eprintln!("No config file found. Generated default: config.toml");
        Ok("config.toml".to_string())
    }

    /// Path to write runtime config overrides (admin panel changes).
    pub fn config_override_path(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.config_file_path)
    }
}

#[cfg(test)]
mod distribution_tests {
    use super::*;

    #[test]
    fn database_path_uses_tokreef_default_or_explicit_configuration() {
        let defaults: DatabaseConfig = toml::from_str("").unwrap();
        assert_eq!(defaults.path, "/data/tokreef.db");
        let custom: DatabaseConfig = toml::from_str(r#"path = "/custom/accounts.db""#).unwrap();
        assert_eq!(custom.path, "/custom/accounts.db");
    }
}
