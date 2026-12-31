use crate::{
    application::queries::{AdminUser, ImportResult},
    auth::sso::SsoUserInfo,
    billing::model::*,
    error::AppError,
    grant::model::QuotaGrant,
    model::model::*,
    model_access::model::*,
    org::model::*,
    quota::model::*,
    statistics::model::*,
    user::model::*,
};
use std::sync::Arc;

#[async_trait::async_trait]
pub trait AuditStore: Send + Sync {
    async fn control_event(
        &self,
        actor: &str,
        action: &str,
        target: &str,
        outcome: &str,
    ) -> Result<(), AppError>;
    async fn audit_logs(
        &self,
        query: crate::application::queries::AuditLogQuery,
    ) -> Result<serde_json::Value, AppError>;
    async fn purge_records(&self, retention: &crate::config::RetentionConfig) -> Result<(), AppError>;
    async fn request_logs(
        &self,
        query: crate::application::queries::RequestLogQuery,
        redact: bool,
    ) -> Result<serde_json::Value, AppError>;
    async fn write_audit_log(
        &self,
        admin_user_id: &str,
        action: &str,
        target_type: &str,
        target_id: &str,
        details: Option<&str>,
    );
}

#[async_trait::async_trait]
pub trait BudgetStore: Send + Sync {
    async fn issue_budget(
        &self,
        actor: crate::application::budget::Actor<'_>,
        req: crate::application::budget::AllocateReq,
    ) -> Result<QuotaGrant, AppError>;
    async fn summary(&self, user: &str) -> Result<crate::user::model::UserQuotaInfo, AppError>;
    async fn allocatable_from(&self, node_id: &str) -> Result<i64, AppError>;
    async fn allocated_from(&self, source_org_node_id: &str) -> Result<i64, AppError>;
    async fn deduct_from_user(&self, user_id: &str, cost_microcents: i64) -> Result<i64, AppError>;
    async fn get_global_config(&self) -> Result<QuotaConfig, AppError>;
    async fn list_owner_grants(&self, owner_type: &str, owner_id: &str) -> Result<Vec<QuotaGrant>, AppError>;
    async fn node_capacity(&self, node_id: &str, now: &str) -> Result<i64, AppError>;
    async fn outflow_from(&self, source_org_node_id: &str) -> Result<(i64, i64, i64), AppError>;
    async fn transfer_user_org(
        &self,
        admin: &str,
        user_id: &str,
        from_org_node_id: &str,
        to_org_node_id: Option<&str>,
    ) -> Result<u64, AppError>;
    async fn update_global_config(
        &self,
        admin: &str,
        default_monthly_microcents: i64,
        reset_day_of_month: i32,
        usd_to_cny_rate: f64,
        display_currency: &str,
    ) -> Result<(), AppError>;
    async fn user_remaining(&self, user_id: &str) -> Result<i64, AppError>;
    async fn void_topup(&self, admin: &str, grant_id: &str) -> Result<(), AppError>;
}

#[async_trait::async_trait]
pub trait EmployeesStore: Send + Sync {
    async fn create_user(
        &self,
        req: CreateUserRequest,
        admin: &str,
        opening: Option<&crate::application::budget::Opening>,
    ) -> Result<UserResponse, AppError>;
    async fn find_user_by_employee_id(&self, employee_id: &str) -> Result<Option<User>, AppError>;
    async fn find_user_by_id(&self, id: &str) -> Result<Option<User>, AppError>;
    async fn get_batch_result(&self, batch_id: &str) -> Result<(String, String), AppError>;
    async fn get_user_detail(&self, id: &str) -> Result<UserResponse, AppError>;
    async fn import_users_from_csv(
        &self,
        admin_id: &str,
        file_name: &str,
        csv_data: &[u8],
        opening: Option<&crate::application::budget::Opening>,
    ) -> Result<(BatchImportResult, String), AppError>;
    async fn list_batch_imports(
        &self,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<BatchImport>, i64), AppError>;
    async fn list_users(&self, query: UserListQuery) -> Result<UserListResponse, AppError>;
    async fn update_user(&self, id: &str, req: UpdateUserRequest) -> Result<UserResponse, AppError>;
}

#[async_trait::async_trait]
pub trait IdentityStore: Send + Sync {
    async fn find_admin_by_id(&self, id: &str) -> Result<Option<AdminUser>, AppError>;
    async fn find_admin_by_username(&self, username: &str) -> Result<Option<AdminUser>, AppError>;
    async fn insert_admin(&self, actor: &str, user: &AdminUser) -> Result<(), AppError>;
    async fn list_admins(&self) -> Result<Vec<AdminUser>, AppError>;
    async fn provision_user(
        &self,
        info: SsoUserInfo,
        default_email_domain: &str,
    ) -> Result<UserResponse, AppError>;
    async fn set_auditor(&self, actor: &str, id: &str, active: bool) -> Result<(), AppError>;
    async fn update_admin_login_time(&self, id: &str) -> Result<(), AppError>;
    async fn update_admin_password(&self, id: &str, new_hash: &str, expected: i64) -> Result<(), AppError>;
}

#[async_trait::async_trait]
pub trait ImportsStore: Send + Sync {
    async fn import_managers(&self, csv_data: &[u8]) -> Result<ImportResult, AppError>;
    async fn import_members(&self, csv_data: &[u8], admin: &str) -> Result<ImportResult, AppError>;
    async fn import_orgs(&self, csv_data: &[u8]) -> Result<ImportResult, AppError>;
}

#[async_trait::async_trait]
pub trait ModelsStore: Send + Sync {
    async fn add_preset_item(&self, preset_id: &str, model: &str) -> Result<(), AppError>;
    async fn add_user_model(
        &self,
        actor: crate::application::budget::Actor<'_>,
        user_id: &str,
        model: &str,
    ) -> Result<(), AppError>;
    async fn apply_preset_to_user(
        &self,
        actor: crate::application::budget::Actor<'_>,
        preset_id: &str,
        user_id: &str,
    ) -> Result<usize, AppError>;
    async fn create_model(
        &self,
        model_name: &str,
        display_name: Option<&str>,
        upstream_model_id: Option<&str>,
        input_price: i64,
        output_price: i64,
        currency: &str,
        cache: CachePrices,
        policy: Policy,
        profile: Profile,
    ) -> Result<ModelConfig, AppError>;
    async fn create_preset(
        &self,
        name: &str,
        description: &str,
        created_by: &str,
    ) -> Result<ModelPreset, AppError>;
    async fn delete_preset(&self, preset_id: &str) -> Result<(), AppError>;
    async fn disable_model(&self, id: &str) -> Result<(), AppError>;
    async fn enable_model(&self, id: &str) -> Result<(), AppError>;
    async fn find_model_by_id(&self, id: &str) -> Result<Option<ModelConfig>, AppError>;
    async fn get_preset(&self, preset_id: &str) -> Result<Option<ModelPreset>, AppError>;
    async fn get_pricing_config(&self) -> Result<PricingConfigRow, AppError>;
    async fn list_models(&self) -> Result<Vec<ModelConfig>, AppError>;
    async fn list_preset_items(&self, preset_id: &str) -> Result<Vec<String>, AppError>;
    async fn list_presets_by_creator(&self, created_by: &str) -> Result<Vec<ModelPreset>, AppError>;
    async fn list_user_models(&self, user_id: &str) -> Result<Vec<String>, AppError>;
    async fn public_models(&self) -> Result<Vec<crate::model::model::PublicModelInfo>, AppError>;
    async fn remove_preset_item(&self, preset_id: &str, model: &str) -> Result<(), AppError>;
    async fn remove_user_model(
        &self,
        actor: crate::application::budget::Actor<'_>,
        user_id: &str,
        model: &str,
    ) -> Result<(), AppError>;
    async fn update_model(&self, id: &str, patch: &UpdateModelRequest) -> Result<(), AppError>;
    async fn update_pricing_config(
        &self,
        base_input: i64,
        base_output: i64,
        cache_hit_ratio: i64,
        cache_creation_ratio: i64,
    ) -> Result<(), AppError>;
}

#[async_trait::async_trait]
pub trait OrganizationStore: Send + Sync {
    async fn add_manager(&self, node_id: &str, user_id: &str) -> Result<(), AppError>;
    async fn add_membership(&self, user_id: &str, org_node_id: &str) -> Result<(), AppError>;
    async fn create_node(&self, code: &str, name: &str, parent_id: Option<&str>)
        -> Result<OrgNode, AppError>;
    async fn list_all_members(&self, search: Option<&str>) -> Result<Vec<OrgMemberRow>, AppError>;
    async fn list_all_nodes(&self) -> Result<Vec<OrgNode>, AppError>;
    async fn list_children(&self, parent_id: Option<&str>) -> Result<Vec<OrgNode>, AppError>;
    async fn list_manager_members(
        &self,
        manager_user_id: &str,
        search: Option<&str>,
    ) -> Result<Vec<OrgMemberRow>, AppError>;
    async fn list_manager_nodes(&self, user_id: &str) -> Result<Vec<OrgNode>, AppError>;
    async fn list_manager_subtree_nodes(&self, user_id: &str) -> Result<Vec<OrgNode>, AppError>;
    async fn list_node_managers(&self, node_id: &str) -> Result<Vec<NodeMember>, AppError>;
    async fn list_user_nodes(&self, user_id: &str) -> Result<Vec<OrgNode>, AppError>;
    async fn manager_can_manage_user(
        &self,
        manager_user_id: &str,
        target_user_id: &str,
    ) -> Result<bool, AppError>;
    async fn members_of_node(&self, node_id: &str) -> Result<Vec<NodeMember>, AppError>;
    async fn move_node(&self, node_id: &str, new_parent_id: Option<&str>) -> Result<(), AppError>;
    async fn remove_manager(&self, node_id: &str, user_id: &str) -> Result<(), AppError>;
    async fn remove_membership(&self, user_id: &str, org_node_id: &str) -> Result<(), AppError>;
    async fn subtree(&self, node_id: &str) -> Result<Vec<OrgNode>, AppError>;
    async fn user_manages_node(&self, user_id: &str, target_node_id: &str) -> Result<bool, AppError>;
    async fn users_in_subtree(&self, node_id: &str) -> Result<Vec<String>, AppError>;
}

#[async_trait::async_trait]
pub trait ReportsStore: Send + Sync {
    async fn profile(
        &self,
        user_id: &str,
    ) -> Result<
        (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
        AppError,
    >;
    async fn query_agent_usage_summary(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        rate: f64,
    ) -> Result<AgentUsageSummary, AppError>;
    async fn query_department_stats(
        &self,
        start: &str,
        end: &str,
        group_by: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<DepartmentGroupRow>, AppError>;
    async fn query_model_daily_trend(
        &self,
        model_name: &str,
        start: &str,
        end: &str,
    ) -> Result<Vec<ModelDailyTrendPoint>, AppError>;
    async fn query_model_detail(
        &self,
        model_name: &str,
        start: &str,
        end: &str,
    ) -> Result<Option<ModelDetailSummary>, AppError>;
    async fn query_model_ranking(
        &self,
        start: &str,
        end: &str,
        sort_by: &str,
    ) -> Result<Vec<ModelRankingRow>, AppError>;
    async fn query_model_top_users(
        &self,
        model_name: &str,
        start: &str,
        end: &str,
        limit: i64,
    ) -> Result<Vec<ModelTopUser>, AppError>;
    async fn query_org_node_stats(
        &self,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<DepartmentGroupRow>, AppError>;
    async fn query_overview(
        &self,
        start: &str,
        end: &str,
        display: &str,
        usd_to_cny_rate: f64,
    ) -> Result<OverviewStats, AppError>;
    async fn query_quota_alerts(&self, threshold_pct: f64) -> Result<Vec<QuotaAlertRow>, AppError>;
    async fn query_trends(
        &self,
        start: &str,
        end: &str,
        granularity: &str,
        model: Option<&str>,
        user_id: Option<&str>,
        display: &str,
        rate: f64,
    ) -> Result<Vec<TrendDataPoint>, AppError>;
    async fn query_user_daily_trend(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<DailyTrendPoint>, AppError>;
    async fn query_user_detail_summary(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<UserDetailSummary, AppError>;
    async fn query_user_model_breakdown(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<UserModelBreakdown>, AppError>;
    async fn query_user_ranking(
        &self,
        start: &str,
        end: &str,
        sort_by: &str,
        business_unit: Option<&str>,
        department: Option<&str>,
        org_node_id: Option<&str>,
        page: i64,
        page_size: i64,
        display: &str,
        rate: f64,
    ) -> Result<(Vec<UserRankingRow>, i64), AppError>;
}

#[async_trait::async_trait]
pub trait UsageStore: Send + Sync {
    async fn export_usage_records(&self, query: &UsageQuery) -> Result<Vec<UsageRecord>, AppError>;
    async fn get_usage_summary(
        &self,
        user_id: Option<&str>,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<UsageSummary, AppError>;
    async fn get_user_usage(
        &self,
        user_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<UsageRecord>, i64), AppError>;
    async fn list_usage_records(&self, query: &UsageQuery) -> Result<(Vec<UsageRecord>, i64), AppError>;
}

pub struct Stores {
    pub review: Arc<dyn crate::application::review::stats::Store>,
    pub credentials: Arc<dyn super::credentials::Credentials>,
    pub access: Arc<dyn super::access::AccessReader>,
    pub gateway: Arc<dyn super::gateway::GatewayStore>,
    pub audit: Arc<dyn AuditStore>,
    pub budget: Arc<dyn BudgetStore>,
    pub employees: Arc<dyn EmployeesStore>,
    pub identity: Arc<dyn IdentityStore>,
    pub imports: Arc<dyn ImportsStore>,
    pub models: Arc<dyn ModelsStore>,
    pub organization: Arc<dyn OrganizationStore>,
    pub reports: Arc<dyn ReportsStore>,
    pub usage: Arc<dyn UsageStore>,
}
