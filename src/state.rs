use crate::application::cache::Caches;

use crate::config::{
    AppConfig, ClaudeUpstreamConfig, RetentionConfig, SsoConfig, SsoExchangeConfig, UpstreamConfig,
};

pub use crate::domains::billing::ModelPricing;
/// Hot-reloadable JWT settings. Swapping `jwt_secret` invalidates every
/// already-issued token immediately (same net effect as a restart).
#[derive(Clone, Debug)]
pub struct AuthLive {
    pub jwt_secret: String,
    pub jwt_expire_hours: i64,
}

/// Hot-reloadable observability flags (excludes logging init config).
#[derive(Clone, Debug)]
pub struct ObsFlags {
    pub request_logging_enabled: bool,
    pub debug_mode: bool,
    pub first_message_max_chars: usize,
    pub error_detail_max_chars: usize,
}

use crate::application::ports::*;
use std::sync::Arc;

pub struct AppState {
    pub file: Box<dyn crate::application::settings::ConfigFile>,
    pub stores: Stores,
    pub caches: Arc<Caches>,
    pub runtime: Arc<Runtime>,
}

pub struct Runtime {
    pub(crate) registration_slots: tokio::sync::Semaphore,
    pub(crate) registrations: crate::application::intents::Registrations,
    pub(crate) owner_id: String,
    pub(crate) inflight: std::sync::Mutex<
        std::collections::HashMap<String, std::sync::Weak<tokio::sync::OwnedSemaphorePermit>>,
    >,
    /// Serialize the local writer, not authorization or upstream I/O.
    pub(crate) settlement_writer: Arc<tokio::sync::Mutex<()>>,
    pub(crate) queue_slots: crate::application::intents::Waiters,
    pub(crate) settlement_capacity: Arc<tokio::sync::Semaphore>,
    pub(crate) limits: crate::interfaces::limits::Limits,
    pub review: crate::application::review::Service,
    pub anti_distillation: std::sync::atomic::AtomicBool,
    pub debug_until: std::sync::RwLock<Option<std::time::Instant>>,
    pub(crate) sessions: Box<dyn crate::application::session::SessionStore>,
    /// Startup snapshot. Sections that are hot-reloadable live in the `*_live`
    /// fields below and MUST be read from there, not from here.
    pub config: AppConfig,
    // Hot-reloadable config sections (updated without restart)
    pub upstream_live: std::sync::RwLock<UpstreamConfig>,
    pub claude_upstream_live: std::sync::RwLock<Option<ClaudeUpstreamConfig>>,
    pub auth_live: std::sync::RwLock<AuthLive>,
    pub sso_live: std::sync::RwLock<SsoConfig>,
    pub sso_exchange_live: std::sync::RwLock<SsoExchangeConfig>,
    pub obs_live: std::sync::RwLock<ObsFlags>,
    pub retention_live: std::sync::RwLock<RetentionConfig>,
    /// Serializes the read-modify-write of the config file in
    /// `update_system_config`. Without it, two concurrent admin saves can drop
    /// one section from disk while its live value stays applied in memory.
    pub config_write_lock: tokio::sync::Mutex<()>,

    /// Cached USD↔CNY rate from quota_configs (updated on admin config change).
    /// Used to convert CNY model spend to USD cents for quota deduction.
    pub usd_to_cny_rate: std::sync::RwLock<f64>,
    /// Cached global display currency ('USD' | 'CNY') from quota_configs.
    /// Drives read/display-time conversion of aggregate stats & quota amounts.
    /// Storage stays native/USD; never affects billing deduction.
    pub display_currency: std::sync::RwLock<String>,
    /// Hot-reloadable upstream timeout (updated on admin config change)
    pub upstream_timeout_secs: std::sync::atomic::AtomicU64,
}

impl Runtime {
    pub fn guard_default(&self) -> bool {
        self.anti_distillation.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn debug_active(&self) -> bool {
        self.debug_until
            .read()
            .unwrap()
            .is_some_and(|d| std::time::Instant::now() < d)
    }
}
impl AppState {
    pub fn new(
        file: Box<dyn crate::application::settings::ConfigFile>,
        cfg: AppConfig,
        stores: Stores,
        caches: Caches,
        initial_rate: f64,
        initial_display_currency: String,
    ) -> Self {
        crate::domains::prompt_guard::initialize();
        let limits = crate::interfaces::limits::Limits::default();
        let writer = Arc::new(tokio::sync::Mutex::new(()));
        let runtime = Runtime {
            registration_slots: tokio::sync::Semaphore::new(
                limits.capacity().min(crate::application::intents::WAITERS),
            ),
            registrations: Default::default(),
            owner_id: uuid::Uuid::new_v4().to_string(),
            inflight: Default::default(),
            settlement_writer: writer.clone(),
            queue_slots: crate::application::intents::Waiters::new(
                limits.capacity().min(crate::application::intents::WAITERS),
            ),
            settlement_capacity: Arc::new(tokio::sync::Semaphore::new(limits.capacity())),
            limits,
            review: crate::application::review::Service::new(
                cfg.review.clone(),
                writer,
                Box::new(crate::infrastructure::upstream::review::HttpReviewer),
            ),
            anti_distillation: std::sync::atomic::AtomicBool::new(cfg.security.anti_distillation_enabled),
            debug_until: Default::default(),
            sessions: Box::<crate::infrastructure::sessions::Sessions>::default(),
            upstream_live: std::sync::RwLock::new(cfg.upstream.clone()),
            claude_upstream_live: std::sync::RwLock::new(cfg.claude_upstream.clone()),
            auth_live: std::sync::RwLock::new(AuthLive {
                jwt_secret: cfg.auth.jwt_secret.clone(),
                jwt_expire_hours: cfg.auth.jwt_expire_hours,
            }),
            sso_live: std::sync::RwLock::new(cfg.sso.clone()),
            sso_exchange_live: std::sync::RwLock::new(cfg.sso_exchange.clone()),
            obs_live: std::sync::RwLock::new(ObsFlags {
                request_logging_enabled: cfg.observability.request_logging_enabled,
                debug_mode: false,
                first_message_max_chars: cfg.observability.first_message_max_chars,
                error_detail_max_chars: cfg.observability.error_detail_max_chars,
            }),
            retention_live: std::sync::RwLock::new(cfg.storage.retention.clone()),
            config_write_lock: tokio::sync::Mutex::new(()),
            config: cfg.clone(),

            usd_to_cny_rate: std::sync::RwLock::new(initial_rate),
            display_currency: std::sync::RwLock::new(initial_display_currency),
            upstream_timeout_secs: std::sync::atomic::AtomicU64::new(cfg.upstream.timeout_secs),
        };
        Self {
            file,
            stores,
            caches: Arc::new(caches),
            runtime: Arc::new(runtime),
        }
    }
}

#[derive(Clone)]
pub struct GatewayState {
    pub(crate) queue_remaining: std::time::Duration,
    pub(crate) provider_id: String,
    // Clones moved into streaming and asynchronous billing share this reservation.
    pub(crate) request_id: String,
    pub(crate) settlement_slot: Option<Arc<tokio::sync::OwnedSemaphorePermit>>,
    pub(crate) review_config: Arc<crate::domains::review::ReviewConfig>,
    pub(crate) review_target: Option<crate::application::access::Target>,
    pub(crate) guard_enabled: bool,
    pub(crate) observation: Option<Arc<crate::application::review::Observation>>,
    /// Set on admission. Billing and access always use the gateway's own name.
    pub(crate) upstream_model: Option<String>,
    pub stores: GatewayStores,
    pub runtime: Arc<Runtime>,
    pub caches: Arc<Caches>,
}
#[derive(Clone)]
pub struct GatewayStores {
    pub gateway: Arc<dyn crate::application::gateway::GatewayStore>,
    pub access: Arc<dyn crate::application::access::AccessReader>,
    pub usage: Arc<dyn UsageStore>,
    pub budget: Arc<dyn BudgetStore>,
}

#[derive(Clone)]
pub struct PortalState {
    pub stores: PortalStores,
    pub runtime: Arc<Runtime>,
}
#[derive(Clone)]
pub struct PortalStores {
    pub credentials: Arc<dyn crate::application::credentials::Credentials>,
    pub employees: Arc<dyn EmployeesStore>,
    pub reports: Arc<dyn ReportsStore>,
    pub organization: Arc<dyn OrganizationStore>,
    pub usage: Arc<dyn UsageStore>,
    pub budget: Arc<dyn BudgetStore>,
    pub models: Arc<dyn ModelsStore>,
}
