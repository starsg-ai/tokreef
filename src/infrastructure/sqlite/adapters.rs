use crate::application::ports::*;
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
use sqlx::SqlitePool;
use std::sync::Arc;

#[async_trait::async_trait]
impl AuditStore for SqlitePool {
    async fn control_event(
        &self,
        actor: &str,
        action: &str,
        target: &str,
        outcome: &str,
    ) -> Result<(), AppError> {
        let mut conn = self.acquire().await?;
        super::audit::record(
            &mut conn,
            Some(actor),
            action,
            "system",
            target,
            serde_json::json!({"outcome":outcome}),
        )
        .await?;
        Ok(())
    }
    async fn audit_logs(
        &self,
        query: crate::application::queries::AuditLogQuery,
    ) -> Result<serde_json::Value, AppError> {
        crate::infrastructure::sqlite::queries::audit_logs(self, query).await
    }
    async fn purge_records(&self, retention: &crate::config::RetentionConfig) -> Result<(), AppError> {
        crate::infrastructure::sqlite::queries::purge_records(self, retention).await
    }
    async fn request_logs(
        &self,
        query: crate::application::queries::RequestLogQuery,
        redact: bool,
    ) -> Result<serde_json::Value, AppError> {
        crate::infrastructure::sqlite::queries::request_logs(self, query, redact).await
    }
    async fn write_audit_log(
        &self,
        admin_user_id: &str,
        action: &str,
        target_type: &str,
        target_id: &str,
        details: Option<&str>,
    ) {
        crate::write_audit_log(self, admin_user_id, action, target_type, target_id, details).await
    }
}

#[async_trait::async_trait]
impl BudgetStore for SqlitePool {
    async fn issue_budget(
        &self,
        actor: crate::application::budget::Actor<'_>,
        req: crate::application::budget::AllocateReq,
    ) -> Result<QuotaGrant, AppError> {
        super::grant_service::issue_budget(self, actor, req).await
    }
    async fn summary(&self, user: &str) -> Result<crate::user::model::UserQuotaInfo, AppError> {
        super::quota_service::summary(self, user).await
    }
    async fn allocatable_from(&self, node_id: &str) -> Result<i64, AppError> {
        crate::grant::service::allocatable_from(self, node_id).await
    }
    async fn allocated_from(&self, source_org_node_id: &str) -> Result<i64, AppError> {
        crate::grant::repository::allocated_from(self, source_org_node_id).await
    }
    async fn deduct_from_user(&self, user_id: &str, cost_microcents: i64) -> Result<i64, AppError> {
        crate::grant::service::deduct_from_user(self, user_id, cost_microcents).await
    }
    async fn get_global_config(&self) -> Result<QuotaConfig, AppError> {
        crate::quota::repository::get_global_config(self).await
    }
    async fn list_owner_grants(&self, owner_type: &str, owner_id: &str) -> Result<Vec<QuotaGrant>, AppError> {
        crate::grant::repository::list_owner_grants(self, owner_type, owner_id).await
    }
    async fn node_capacity(&self, node_id: &str, now: &str) -> Result<i64, AppError> {
        crate::grant::repository::node_capacity(self, node_id, now).await
    }
    async fn outflow_from(&self, source_org_node_id: &str) -> Result<(i64, i64, i64), AppError> {
        crate::grant::repository::outflow_from(self, source_org_node_id).await
    }
    async fn transfer_user_org(
        &self,
        admin: &str,
        user_id: &str,
        from_org_node_id: &str,
        to_org_node_id: Option<&str>,
    ) -> Result<u64, AppError> {
        crate::grant::service::transfer_user_org(self, admin, user_id, from_org_node_id, to_org_node_id).await
    }
    async fn update_global_config(
        &self,
        admin: &str,
        default_monthly_microcents: i64,
        reset_day_of_month: i32,
        usd_to_cny_rate: f64,
        display_currency: &str,
    ) -> Result<(), AppError> {
        let mut tx = self.begin().await?;
        super::audit::record(&mut tx,Some(admin),"update_budget_template","quota_configs","1",serde_json::json!({"monthly":default_monthly_microcents,"reset_day":reset_day_of_month,"currency":display_currency,"rate":usd_to_cny_rate})).await?;
        crate::quota::repository::update_global_config(
            &mut *tx,
            default_monthly_microcents,
            reset_day_of_month,
            usd_to_cny_rate,
            display_currency,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn user_remaining(&self, user_id: &str) -> Result<i64, AppError> {
        crate::grant::service::user_remaining(self, user_id).await
    }
    async fn void_topup(&self, admin: &str, grant_id: &str) -> Result<(), AppError> {
        crate::grant::service::void_topup(self, admin, grant_id).await
    }
}

#[async_trait::async_trait]
impl EmployeesStore for super::credentials::KeyDb {
    async fn create_user(
        &self,
        req: CreateUserRequest,
        admin: &str,
        opening: Option<&crate::application::budget::Opening>,
    ) -> Result<UserResponse, AppError> {
        crate::user::service::create_with_budget(self, req, Some(admin), opening, None).await
    }
    async fn find_user_by_employee_id(&self, employee_id: &str) -> Result<Option<User>, AppError> {
        crate::user::repository::find_user_by_employee_id(self, employee_id).await
    }
    async fn find_user_by_id(&self, id: &str) -> Result<Option<User>, AppError> {
        crate::user::repository::find_user_by_id(self, id).await
    }
    async fn get_batch_result(&self, batch_id: &str) -> Result<(String, String), AppError> {
        crate::user::service::get_batch_result(self, batch_id).await
    }
    async fn get_user_detail(&self, id: &str) -> Result<UserResponse, AppError> {
        crate::user::service::get_user_detail(self, id).await
    }
    async fn import_users_from_csv(
        &self,
        admin_id: &str,
        file_name: &str,
        csv_data: &[u8],
        opening: Option<&crate::application::budget::Opening>,
    ) -> Result<(BatchImportResult, String), AppError> {
        crate::user::service::import_with_budget(self, admin_id, file_name, csv_data, opening).await
    }
    async fn list_batch_imports(
        &self,
        page: u32,
        page_size: u32,
    ) -> Result<(Vec<BatchImport>, i64), AppError> {
        crate::user::repository::list_batch_imports(self, page, page_size).await
    }
    async fn list_users(&self, query: UserListQuery) -> Result<UserListResponse, AppError> {
        crate::user::service::list_users(self, query).await
    }
    async fn update_user(&self, id: &str, req: UpdateUserRequest) -> Result<UserResponse, AppError> {
        crate::user::service::update_user(self, id, req).await
    }
}

#[async_trait::async_trait]
impl IdentityStore for super::credentials::KeyDb {
    async fn find_admin_by_id(&self, id: &str) -> Result<Option<AdminUser>, AppError> {
        crate::auth::repository::find_admin_by_id(self, id).await
    }
    async fn find_admin_by_username(&self, username: &str) -> Result<Option<AdminUser>, AppError> {
        crate::auth::repository::find_admin_by_username(self, username).await
    }
    async fn insert_admin(&self, actor: &str, user: &AdminUser) -> Result<(), AppError> {
        let mut tx = self.pool.begin().await?;
        crate::auth::repository::insert_admin(&mut *tx, user).await?;
        super::audit::record(
            &mut tx,
            Some(actor),
            "create_auditor",
            "admin",
            &user.id,
            serde_json::json!({}),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn list_admins(&self) -> Result<Vec<AdminUser>, AppError> {
        crate::auth::repository::list_admins(self).await
    }
    async fn provision_user(
        &self,
        info: SsoUserInfo,
        default_email_domain: &str,
    ) -> Result<UserResponse, AppError> {
        crate::auth::sso::provision_user(self, info, default_email_domain).await
    }
    async fn set_auditor(&self, actor: &str, id: &str, active: bool) -> Result<(), AppError> {
        crate::infrastructure::sqlite::queries::set_auditor(self, actor, id, active).await
    }
    async fn update_admin_login_time(&self, id: &str) -> Result<(), AppError> {
        crate::auth::repository::update_admin_login_time(self, id).await
    }
    async fn update_admin_password(&self, id: &str, new_hash: &str, expected: i64) -> Result<(), AppError> {
        crate::auth::repository::update_admin_password(self, id, new_hash, expected).await
    }
}

#[async_trait::async_trait]
impl ImportsStore for super::credentials::KeyDb {
    async fn import_managers(&self, csv_data: &[u8]) -> Result<ImportResult, AppError> {
        crate::import::service::import_managers(self, csv_data).await
    }
    async fn import_members(&self, csv_data: &[u8], admin: &str) -> Result<ImportResult, AppError> {
        crate::import::service::import_members(self, csv_data, admin).await
    }
    async fn import_orgs(&self, csv_data: &[u8]) -> Result<ImportResult, AppError> {
        crate::import::service::import_orgs(self, csv_data).await
    }
}

#[async_trait::async_trait]
impl ModelsStore for SqlitePool {
    async fn add_preset_item(&self, preset_id: &str, model: &str) -> Result<(), AppError> {
        crate::model_access::repository::add_preset_item(self, preset_id, model).await
    }
    async fn add_user_model(
        &self,
        actor: crate::application::budget::Actor<'_>,
        user_id: &str,
        model: &str,
    ) -> Result<(), AppError> {
        super::model_access_repository::change_access(
            self,
            actor,
            user_id,
            super::model_access_repository::Change::Add(model),
        )
        .await
        .map(|_| ())
    }
    async fn apply_preset_to_user(
        &self,
        actor: crate::application::budget::Actor<'_>,
        preset_id: &str,
        user_id: &str,
    ) -> Result<usize, AppError> {
        super::model_access_repository::change_access(
            self,
            actor,
            user_id,
            super::model_access_repository::Change::Preset(preset_id),
        )
        .await
    }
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
    ) -> Result<ModelConfig, AppError> {
        crate::model::repository::create_model(
            self,
            model_name,
            display_name,
            upstream_model_id,
            input_price,
            output_price,
            currency,
            cache,
            policy,
            profile,
        )
        .await
    }
    async fn create_preset(
        &self,
        name: &str,
        description: &str,
        created_by: &str,
    ) -> Result<ModelPreset, AppError> {
        crate::model_access::repository::create_preset(self, name, description, created_by).await
    }
    async fn delete_preset(&self, preset_id: &str) -> Result<(), AppError> {
        crate::model_access::repository::delete_preset(self, preset_id).await
    }
    async fn disable_model(&self, id: &str) -> Result<(), AppError> {
        crate::model::repository::disable_model(self, id).await
    }
    async fn enable_model(&self, id: &str) -> Result<(), AppError> {
        crate::model::repository::enable_model(self, id).await
    }
    async fn find_model_by_id(&self, id: &str) -> Result<Option<ModelConfig>, AppError> {
        crate::model::repository::find_model_by_id(self, id).await
    }
    async fn get_preset(&self, preset_id: &str) -> Result<Option<ModelPreset>, AppError> {
        crate::model_access::repository::get_preset(self, preset_id).await
    }
    async fn get_pricing_config(&self) -> Result<PricingConfigRow, AppError> {
        crate::model::repository::get_pricing_config(self).await
    }
    async fn list_models(&self) -> Result<Vec<ModelConfig>, AppError> {
        crate::model::repository::list_models(self).await
    }
    async fn list_preset_items(&self, preset_id: &str) -> Result<Vec<String>, AppError> {
        crate::model_access::repository::list_preset_items(self, preset_id).await
    }
    async fn list_presets_by_creator(&self, created_by: &str) -> Result<Vec<ModelPreset>, AppError> {
        crate::model_access::repository::list_presets_by_creator(self, created_by).await
    }
    async fn list_user_models(&self, user_id: &str) -> Result<Vec<String>, AppError> {
        crate::model_access::repository::list_user_models(self, user_id).await
    }
    async fn public_models(&self) -> Result<Vec<crate::model::model::PublicModelInfo>, AppError> {
        crate::infrastructure::sqlite::queries::public_models(self).await
    }
    async fn remove_preset_item(&self, preset_id: &str, model: &str) -> Result<(), AppError> {
        crate::model_access::repository::remove_preset_item(self, preset_id, model).await
    }
    async fn remove_user_model(
        &self,
        actor: crate::application::budget::Actor<'_>,
        user_id: &str,
        model: &str,
    ) -> Result<(), AppError> {
        super::model_access_repository::change_access(
            self,
            actor,
            user_id,
            super::model_access_repository::Change::Remove(model),
        )
        .await
        .map(|_| ())
    }
    async fn update_model(&self, id: &str, patch: &UpdateModelRequest) -> Result<(), AppError> {
        crate::model::repository::update_model(self, id, patch).await
    }
    async fn update_pricing_config(
        &self,
        base_input: i64,
        base_output: i64,
        cache_hit_ratio: i64,
        cache_creation_ratio: i64,
    ) -> Result<(), AppError> {
        crate::model::repository::update_pricing_config(
            self,
            base_input,
            base_output,
            cache_hit_ratio,
            cache_creation_ratio,
        )
        .await
    }
}

#[async_trait::async_trait]
impl OrganizationStore for SqlitePool {
    async fn add_manager(&self, node_id: &str, user_id: &str) -> Result<(), AppError> {
        crate::org::repository::add_manager(self, node_id, user_id).await
    }
    async fn add_membership(&self, user_id: &str, org_node_id: &str) -> Result<(), AppError> {
        crate::org::repository::add_membership(self, user_id, org_node_id).await
    }
    async fn create_node(
        &self,
        code: &str,
        name: &str,
        parent_id: Option<&str>,
    ) -> Result<OrgNode, AppError> {
        crate::org::repository::create_node(self, code, name, parent_id).await
    }
    async fn list_all_members(&self, search: Option<&str>) -> Result<Vec<OrgMemberRow>, AppError> {
        crate::org::repository::list_all_members(self, search).await
    }
    async fn list_all_nodes(&self) -> Result<Vec<OrgNode>, AppError> {
        crate::org::repository::list_all_nodes(self).await
    }
    async fn list_children(&self, parent_id: Option<&str>) -> Result<Vec<OrgNode>, AppError> {
        crate::org::repository::list_children(self, parent_id).await
    }
    async fn list_manager_members(
        &self,
        manager_user_id: &str,
        search: Option<&str>,
    ) -> Result<Vec<OrgMemberRow>, AppError> {
        crate::org::repository::list_manager_members(self, manager_user_id, search).await
    }
    async fn list_manager_nodes(&self, user_id: &str) -> Result<Vec<OrgNode>, AppError> {
        crate::org::repository::list_manager_nodes(self, user_id).await
    }
    async fn list_manager_subtree_nodes(&self, user_id: &str) -> Result<Vec<OrgNode>, AppError> {
        crate::org::repository::list_manager_subtree_nodes(self, user_id).await
    }
    async fn list_node_managers(&self, node_id: &str) -> Result<Vec<NodeMember>, AppError> {
        crate::org::repository::list_node_managers(self, node_id).await
    }
    async fn list_user_nodes(&self, user_id: &str) -> Result<Vec<OrgNode>, AppError> {
        crate::org::repository::list_user_nodes(self, user_id).await
    }
    async fn manager_can_manage_user(
        &self,
        manager_user_id: &str,
        target_user_id: &str,
    ) -> Result<bool, AppError> {
        crate::org::repository::manager_can_manage_user(self, manager_user_id, target_user_id).await
    }
    async fn members_of_node(&self, node_id: &str) -> Result<Vec<NodeMember>, AppError> {
        crate::org::repository::members_of_node(self, node_id).await
    }
    async fn move_node(&self, node_id: &str, new_parent_id: Option<&str>) -> Result<(), AppError> {
        crate::org::repository::move_node(self, node_id, new_parent_id).await
    }
    async fn remove_manager(&self, node_id: &str, user_id: &str) -> Result<(), AppError> {
        crate::org::repository::remove_manager(self, node_id, user_id).await
    }
    async fn remove_membership(&self, user_id: &str, org_node_id: &str) -> Result<(), AppError> {
        crate::org::repository::remove_membership(self, user_id, org_node_id).await
    }
    async fn subtree(&self, node_id: &str) -> Result<Vec<OrgNode>, AppError> {
        crate::org::repository::subtree(self, node_id).await
    }
    async fn user_manages_node(&self, user_id: &str, target_node_id: &str) -> Result<bool, AppError> {
        crate::org::repository::user_manages_node(self, user_id, target_node_id).await
    }
    async fn users_in_subtree(&self, node_id: &str) -> Result<Vec<String>, AppError> {
        crate::org::repository::users_in_subtree(self, node_id).await
    }
}

#[async_trait::async_trait]
impl ReportsStore for SqlitePool {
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
    > {
        crate::infrastructure::sqlite::queries::profile(self, user_id).await
    }
    async fn query_agent_usage_summary(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        rate: f64,
    ) -> Result<AgentUsageSummary, AppError> {
        crate::statistics::repository::query_agent_usage_summary(self, user_id, start, end, rate).await
    }
    async fn query_department_stats(
        &self,
        start: &str,
        end: &str,
        group_by: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<DepartmentGroupRow>, AppError> {
        crate::statistics::repository::query_department_stats(self, start, end, group_by, display, rate).await
    }
    async fn query_model_daily_trend(
        &self,
        model_name: &str,
        start: &str,
        end: &str,
    ) -> Result<Vec<ModelDailyTrendPoint>, AppError> {
        crate::statistics::repository::query_model_daily_trend(self, model_name, start, end).await
    }
    async fn query_model_detail(
        &self,
        model_name: &str,
        start: &str,
        end: &str,
    ) -> Result<Option<ModelDetailSummary>, AppError> {
        crate::statistics::repository::query_model_detail(self, model_name, start, end).await
    }
    async fn query_model_ranking(
        &self,
        start: &str,
        end: &str,
        sort_by: &str,
    ) -> Result<Vec<ModelRankingRow>, AppError> {
        crate::statistics::repository::query_model_ranking(self, start, end, sort_by).await
    }
    async fn query_model_top_users(
        &self,
        model_name: &str,
        start: &str,
        end: &str,
        limit: i64,
    ) -> Result<Vec<ModelTopUser>, AppError> {
        crate::statistics::repository::query_model_top_users(self, model_name, start, end, limit).await
    }
    async fn query_org_node_stats(
        &self,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<DepartmentGroupRow>, AppError> {
        crate::statistics::repository::query_org_node_stats(self, start, end, display, rate).await
    }
    async fn query_overview(
        &self,
        start: &str,
        end: &str,
        display: &str,
        usd_to_cny_rate: f64,
    ) -> Result<OverviewStats, AppError> {
        crate::statistics::repository::query_overview(self, start, end, display, usd_to_cny_rate).await
    }
    async fn query_quota_alerts(&self, threshold_pct: f64) -> Result<Vec<QuotaAlertRow>, AppError> {
        crate::statistics::repository::query_quota_alerts(self, threshold_pct).await
    }
    async fn query_trends(
        &self,
        start: &str,
        end: &str,
        granularity: &str,
        model: Option<&str>,
        user_id: Option<&str>,
        display: &str,
        rate: f64,
    ) -> Result<Vec<TrendDataPoint>, AppError> {
        crate::statistics::repository::query_trends(
            self,
            start,
            end,
            granularity,
            model,
            user_id,
            display,
            rate,
        )
        .await
    }
    async fn query_user_daily_trend(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<DailyTrendPoint>, AppError> {
        crate::statistics::repository::query_user_daily_trend(self, user_id, start, end, display, rate).await
    }
    async fn query_user_detail_summary(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<UserDetailSummary, AppError> {
        crate::statistics::repository::query_user_detail_summary(self, user_id, start, end, display, rate)
            .await
    }
    async fn query_user_model_breakdown(
        &self,
        user_id: &str,
        start: &str,
        end: &str,
        display: &str,
        rate: f64,
    ) -> Result<Vec<UserModelBreakdown>, AppError> {
        crate::statistics::repository::query_user_model_breakdown(self, user_id, start, end, display, rate)
            .await
    }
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
    ) -> Result<(Vec<UserRankingRow>, i64), AppError> {
        crate::statistics::repository::query_user_ranking(
            self,
            start,
            end,
            sort_by,
            business_unit,
            department,
            org_node_id,
            page,
            page_size,
            display,
            rate,
        )
        .await
    }
}

#[async_trait::async_trait]
impl UsageStore for SqlitePool {
    async fn export_usage_records(&self, query: &UsageQuery) -> Result<Vec<UsageRecord>, AppError> {
        crate::billing::repository::export_usage_records(self, query).await
    }
    async fn get_usage_summary(
        &self,
        user_id: Option<&str>,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<UsageSummary, AppError> {
        crate::billing::repository::get_usage_summary(self, user_id, start, end).await
    }
    async fn get_user_usage(
        &self,
        user_id: &str,
        page: i64,
        page_size: i64,
    ) -> Result<(Vec<UsageRecord>, i64), AppError> {
        crate::billing::repository::get_user_usage(self, user_id, page, page_size).await
    }
    async fn list_usage_records(&self, query: &UsageQuery) -> Result<(Vec<UsageRecord>, i64), AppError> {
        crate::billing::repository::list_usage_records(self, query).await
    }
}

pub fn stores(pool: SqlitePool, provider: Arc<dyn crate::application::credentials::KeyProtector>) -> Stores {
    let secured = Arc::new(super::credentials::KeyDb {
        pool: pool.clone(),
        provider,
    });
    let shared = Arc::new(pool);
    Stores {
        review: shared.clone(),
        access: shared.clone(),
        gateway: shared.clone(),
        audit: shared.clone(),
        budget: shared.clone(),
        credentials: secured.clone(),
        employees: secured.clone(),
        identity: secured.clone(),
        imports: secured.clone(),
        models: shared.clone(),
        organization: shared.clone(),
        reports: shared.clone(),
        usage: shared.clone(),
    }
}
