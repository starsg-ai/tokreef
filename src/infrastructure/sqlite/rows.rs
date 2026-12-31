//! Keep database row decoding out of application contracts.
//! Fields listed after the semicolon may be absent on previous projections.
use sqlx::{sqlite::SqliteRow, FromRow, Row};
macro_rules! sqlite_row {
    ($model:path, [$($field:ident),*]; [$($optional:ident),*]) => {
        impl<'r> FromRow<'r, SqliteRow> for $model {
            fn from_row(row: &'r SqliteRow) -> Result<Self,sqlx::Error> {
                Ok(Self {
                    $($field:row.try_get(stringify!($field))?,)*
                    $($optional:match row.try_get(stringify!($optional)) {
                        Err(sqlx::Error::ColumnNotFound(_))=>Default::default(),
                        result=>result?,
                    },)*
                })
            }
        }
    };
}
sqlite_row!(crate::billing::model::UsageRecord, [settlement_status, settlement_reason, due_usd_microcents, debited_usd_microcents, overage_usd_microcents, id, user_id, model_name, request_id, input_tokens, output_tokens, total_cost_cents, cache_hit_tokens, cache_creation_tokens, request_timestamp, response_latency_ms, status_code, error_message, created_at]; [cache_creation_1h_tokens, user_name, employee_id, currency]);
sqlite_row!(crate::billing::model::UsageSummary, [total_requests, total_input_tokens, total_output_tokens, total_cost_cents]; []);
sqlite_row!(crate::grant::model::QuotaGrant, [id, owner_type, owner_id, source_org_node_id, amount_microcents, used_microcents, grant_kind, valid_from, valid_to, priority, current_period_start, source_label, status, category, created_at, updated_at]; []);
sqlite_row!(crate::model::model::ModelConfig, [can_change_currency, id, model_name, display_name, is_enabled, input_price_per_million_tokens_cents, output_price_per_million_tokens_cents, upstream_model_id, prompt_guard_policy, prompt_guard_profile, provisioned_at, created_at, updated_at]; [cache_read_price_per_million_cents, cache_creation_1h_price_per_million_cents, cache_creation_5m_price_per_million_cents, currency]);
sqlite_row!(crate::model::model::PricingConfigRow, [base_input_price_per_million_cents, base_output_price_per_million_cents]; [cache_hit_price_ratio, cache_creation_price_ratio]);
sqlite_row!(crate::model::model::PublicModelInfo, [model_name, display_name, currency, input_price_per_million_tokens_cents, output_price_per_million_tokens_cents]; []);
sqlite_row!(crate::model_access::model::UserModelAccess, [id, user_id, model, created_at]; []);
sqlite_row!(crate::model_access::model::ModelPreset, [id, name, description, created_by, created_at, updated_at]; []);
sqlite_row!(crate::model_access::model::ModelPresetItem, [id, preset_id, model]; []);
sqlite_row!(crate::org::model::OrgNode, [id, code, parent_id, name, path, depth, created_at, updated_at]; []);
sqlite_row!(crate::org::model::OrgMembership, [id, user_id, org_node_id, created_at]; []);
sqlite_row!(crate::org::model::NodeMember, [id, employee_id, name, email]; []);
sqlite_row!(crate::org::model::OrgNodeBrief, [id, code, name]; []);
sqlite_row!(crate::org::model::OrgMemberRow, [id, employee_id, name, email, org_node_id, org_node_code, org_node_name]; []);
sqlite_row!(crate::user::model::User, [id, employee_id, email, name, business_unit, department, team, is_active, auth_version, created_at, updated_at]; []);
sqlite_row!(crate::user::model::BatchImport, [id, admin_user_id, file_name, total_rows, success_count, skipped_count, failed_count, result_csv, result_expires_at, status, created_at]; []);
sqlite_row!(crate::application::queries::AdminUser, [auth_version,id, username, password_hash, display_name, role, is_active, last_login_at, created_at, updated_at]; []);
sqlite_row!(crate::application::intents::Receipt,[request_id,user_id,model_name,upstream_model,operation,response_mode,route_ref,provider_request_id,state,reason,gmt_create,gmt_modified]; []);
