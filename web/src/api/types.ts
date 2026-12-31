export interface LoginRequest {
  username: string
  password: string
}

export interface LoginResponse {
  csrf: string
  admin: {
    id: string
    username: string
    display_name: string
    role: string
  }
}

export interface User {
  id: string
  employee_id: string
  email: string
  name: string
  business_unit?: string
  department?: string
  team?: string
  is_active: boolean
  created_at: string
  updated_at: string
  sk_prefix?: string
  secret_key?: string
  quota?: {
    amount_microcents: number
    used_microcents: number
    period_start: string
    remaining_microcents: number
  }
}

export interface UserListResponse {
  users: User[]
  total: number
  page: number
  page_size: number
}

export interface ModelConfig {
  can_change_currency: boolean
  id: string
  model_name: string
  display_name?: string
  is_enabled: boolean
  input_price_per_million_tokens_cents: number
  output_price_per_million_tokens_cents: number
  upstream_model_id?: string
  prompt_guard_profile: 'general' | 'gemini'
  prompt_guard_policy: 'inherit' | 'anti_distillation' | 'off'
  created_at: string
  updated_at: string
  cache_read_price_per_million_cents?: number
  cache_creation_5m_price_per_million_cents?: number
  cache_creation_1h_price_per_million_cents?: number
  currency?: string
}

export interface QuotaConfig {
  default_monthly_microcents: number
  reset_day_of_month: number
  usd_to_cny_rate?: number
  display_currency?: string
}

export interface QuotaResponse {
  effective_limit: number
  used: number
  remaining: number
  percentage: number
}

export interface UsageRecord {
  settlement_status?: 'historical' | 'settled' | 'review' | 'no_charge'
  settlement_reason?: string
  due_usd_microcents?: number | null
  debited_usd_microcents?: number | null
  overage_usd_microcents?: number | null
  id: string
  user_id: string
  model_name: string
  request_id: string
  input_tokens: number
  output_tokens: number
  cache_hit_tokens: number
  cache_creation_tokens: number
  total_cost_cents: number
  request_timestamp: string
  response_latency_ms?: number
  status_code?: number
  error_message?: string
  created_at: string
  currency?: string
}

export interface UsageSummary {
  total_requests: number
  total_input_tokens: number
  total_output_tokens: number
  total_cost_cents: number
}

export interface BatchImportResult {
  batch_id: string
  total: number
  success: number
  skipped: number
  failed: number
}

export interface OverviewStats {
  total_requests: number
  total_input_tokens: number
  total_output_tokens: number
  total_cost_cents: number
  active_users: number
  active_models: number
  avg_cost_per_request_cents: number
  avg_latency_ms: number
}

export interface AuditLogEntry {
  id: string
  admin_user_id?: string
  action: string
  target_type?: string
  target_id?: string
  details?: string
  created_at: string
}
