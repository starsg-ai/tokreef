-- TokReef / SQLite baseline

CREATE TABLE admin_users (
    auth_version INTEGER NOT NULL DEFAULT 1 CHECK (auth_version > 0),
    id          TEXT NOT NULL PRIMARY KEY,
    username    TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    display_name TEXT NOT NULL,
    role        TEXT NOT NULL DEFAULT 'admin' CHECK (role IN ('super_admin', 'admin', 'auditor')),
    is_active   INTEGER NOT NULL DEFAULT 1,
    last_login_at TEXT,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE UNIQUE INDEX idx_admin_username ON admin_users (username);

CREATE TABLE users (
    auth_version INTEGER NOT NULL DEFAULT 1,
    id              TEXT NOT NULL PRIMARY KEY,
    employee_id     TEXT NOT NULL UNIQUE,
    email           TEXT NOT NULL UNIQUE,
    name            TEXT NOT NULL,
    business_unit   TEXT,
    department      TEXT,
    team            TEXT,
    is_active       INTEGER NOT NULL DEFAULT 1,
    created_at      TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_users_employee_id ON users (employee_id);
CREATE INDEX idx_users_email ON users (email);
CREATE INDEX idx_users_bu ON users (business_unit);
CREATE INDEX idx_users_dept ON users (department);
CREATE INDEX idx_users_team ON users (team);

CREATE TABLE secret_keys (
    format_version INTEGER NOT NULL DEFAULT 0,
    key_version INTEGER NOT NULL DEFAULT 0,
    sk_ciphertext TEXT NOT NULL DEFAULT '',
    id          TEXT NOT NULL PRIMARY KEY,
    user_id     TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    sk_hash     TEXT NOT NULL,
    sk_prefix   TEXT NOT NULL,
    is_active   INTEGER NOT NULL DEFAULT 1,
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    revoked_at  TEXT
);
CREATE UNIQUE INDEX idx_sk_hash ON secret_keys (sk_hash) WHERE is_active = 1;
CREATE INDEX idx_sk_user ON secret_keys (user_id);

CREATE TABLE quota_configs (
    usd_to_cny_rate REAL NOT NULL DEFAULT 7.0 CHECK(usd_to_cny_rate>0),
    display_currency TEXT NOT NULL DEFAULT 'USD' CHECK(display_currency IN ('USD','CNY')),
    id                          INTEGER NOT NULL PRIMARY KEY CHECK (id = 1),
    default_monthly_microcents  INTEGER NOT NULL DEFAULT 50000000000 CHECK (default_monthly_microcents>=0),
    reset_day_of_month          INTEGER NOT NULL DEFAULT 1 CHECK (reset_day_of_month BETWEEN 1 AND 28),
    updated_at                  TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT OR IGNORE INTO quota_configs (id, default_monthly_microcents, reset_day_of_month)
VALUES (1, 50000000000, 1);

CREATE TABLE pricing_configs (
    cache_creation_price_ratio INTEGER NOT NULL DEFAULT 125,
    cache_hit_price_ratio INTEGER NOT NULL DEFAULT 10,
    id                                  INTEGER NOT NULL PRIMARY KEY CHECK (id = 1),
    base_input_price_per_million_cents  INTEGER NOT NULL DEFAULT 100,
    base_output_price_per_million_cents INTEGER NOT NULL DEFAULT 500,
    updated_at                          TEXT NOT NULL DEFAULT (datetime('now'))
);
INSERT OR IGNORE INTO pricing_configs (id, base_input_price_per_million_cents, base_output_price_per_million_cents)
VALUES (1, 100, 500);

CREATE TABLE model_configs (
    currency TEXT DEFAULT NULL,
    cache_creation_5m_price_per_million_cents INTEGER DEFAULT NULL,
    cache_creation_1h_price_per_million_cents INTEGER DEFAULT NULL,
    cache_read_price_per_million_cents INTEGER DEFAULT NULL,
    id                                      TEXT NOT NULL PRIMARY KEY,
    model_name                              TEXT NOT NULL UNIQUE,
    display_name                            TEXT,
    is_enabled                              INTEGER NOT NULL DEFAULT 0,
    input_price_per_million_tokens_cents    INTEGER NOT NULL DEFAULT 0,
    output_price_per_million_tokens_cents   INTEGER NOT NULL DEFAULT 0,
    upstream_model_id                       TEXT,
    price_synced_at                         TEXT,
    provisioned_at                          TEXT,
    created_at                              TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at                              TEXT NOT NULL DEFAULT (datetime('now')),
    prompt_guard_profile TEXT NOT NULL DEFAULT 'general' CHECK(prompt_guard_profile IN ('general','gemini')),
    prompt_guard_policy TEXT NOT NULL DEFAULT 'inherit'
        CHECK (prompt_guard_policy IN ('inherit', 'off', 'anti_distillation')),
    -- Catalog-controlled cache prices: read = 1, 5m write = 2, 1h write = 4.
    synced_price_fields INTEGER NOT NULL DEFAULT 0
        CHECK (typeof(synced_price_fields) = 'integer' AND synced_price_fields BETWEEN 0 AND 7)
);

CREATE TABLE usage_records (
    currency TEXT,
    cache_creation_1h_tokens INTEGER NOT NULL DEFAULT 0,
    cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
    cache_hit_tokens INTEGER NOT NULL DEFAULT 0,
    id                  TEXT NOT NULL PRIMARY KEY,
    user_id             TEXT NOT NULL,
    model_name          TEXT NOT NULL,
    request_id          TEXT NOT NULL,
    input_tokens        INTEGER NOT NULL DEFAULT 0,
    output_tokens       INTEGER NOT NULL DEFAULT 0,
    total_cost_cents    INTEGER NOT NULL,
    request_timestamp   TEXT NOT NULL DEFAULT (datetime('now')),
    response_latency_ms INTEGER,
    status_code         INTEGER,
    error_message       TEXT,
    created_at          TEXT NOT NULL DEFAULT (datetime('now')),
    settlement_status TEXT NOT NULL DEFAULT 'historical'
        CHECK (settlement_status IN ('historical','settled','no_charge','review')),
    settlement_reason TEXT NOT NULL DEFAULT '',
    due_usd_microcents INTEGER NOT NULL DEFAULT 0
        CHECK (typeof(due_usd_microcents)='integer' AND due_usd_microcents >= 0),
    debited_usd_microcents INTEGER NOT NULL DEFAULT 0
        CHECK (typeof(debited_usd_microcents)='integer' AND debited_usd_microcents BETWEEN 0 AND due_usd_microcents),
    overage_usd_microcents INTEGER NOT NULL DEFAULT 0
        CHECK (typeof(overage_usd_microcents)='integer' AND overage_usd_microcents BETWEEN 0 AND debited_usd_microcents)
        CHECK (
          (settlement_status IN ('historical','no_charge') AND due_usd_microcents=0 AND settlement_reason='')
          OR (settlement_status='settled' AND due_usd_microcents=debited_usd_microcents AND due_usd_microcents>0 AND settlement_reason='')
          OR (settlement_status='review' AND debited_usd_microcents=0 AND settlement_reason IN ('missing_usage','missing_price','no_grant'))
        )
);
CREATE INDEX idx_ur_user_time ON usage_records (user_id, request_timestamp);
CREATE INDEX idx_ur_model_time ON usage_records (model_name, request_timestamp);
CREATE UNIQUE INDEX unq_ur_request_id ON usage_records(request_id);
CREATE INDEX idx_ur_review_time ON usage_records(request_timestamp,id) WHERE settlement_status='review';

CREATE TABLE request_logs (
    first_token_ms INTEGER,
    response_body TEXT,
    request_body TEXT,
    id                  TEXT NOT NULL PRIMARY KEY,
    usage_record_id     TEXT NOT NULL,
    user_id             TEXT NOT NULL,
    request_method      TEXT NOT NULL,
    request_path        TEXT NOT NULL,
    request_model       TEXT,
    request_stream      INTEGER NOT NULL DEFAULT 0,
    request_message_count INTEGER DEFAULT 0,
    first_user_message  TEXT,
    response_finish_reason TEXT,
    error_type          TEXT,
    error_detail        TEXT,
    upstream_latency_ms INTEGER,
    total_latency_ms    INTEGER,
    client_ip           TEXT,
    user_agent          TEXT,
    created_at          TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_rl_user_time ON request_logs (user_id, created_at);
CREATE INDEX idx_rl_usage ON request_logs (usage_record_id);

CREATE TABLE admin_audit_log (
    id              TEXT NOT NULL PRIMARY KEY,
    admin_user_id   TEXT REFERENCES admin_users(id) ON DELETE SET NULL,
    action          TEXT NOT NULL,
    target_type     TEXT,
    target_id       TEXT,
    details         TEXT,
    created_at      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_aal_time ON admin_audit_log (created_at);
CREATE INDEX idx_aal_admin ON admin_audit_log (admin_user_id);

CREATE TABLE batch_imports (
    issued_key_refs TEXT NOT NULL DEFAULT '[]',
    id              TEXT NOT NULL PRIMARY KEY,
    admin_user_id   TEXT NOT NULL REFERENCES admin_users(id),
    file_name       TEXT NOT NULL,
    total_rows      INTEGER NOT NULL DEFAULT 0,
    success_count   INTEGER NOT NULL DEFAULT 0,
    skipped_count   INTEGER NOT NULL DEFAULT 0,
    failed_count    INTEGER NOT NULL DEFAULT 0,
    result_csv      TEXT,
    result_expires_at TEXT,
    status          TEXT NOT NULL DEFAULT 'processing' CHECK (status IN ('processing', 'completed', 'failed')),
    created_at      TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_bi_admin ON batch_imports (admin_user_id);
CREATE INDEX idx_bi_time ON batch_imports (created_at);

CREATE TABLE org_node (
    id           TEXT NOT NULL PRIMARY KEY,
    code         TEXT NOT NULL DEFAULT '',
    parent_id    TEXT REFERENCES org_node(id) ON DELETE RESTRICT,
    name         TEXT NOT NULL DEFAULT '',
    path         TEXT NOT NULL DEFAULT '',
    depth        INTEGER NOT NULL DEFAULT 0,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);
CREATE INDEX idx_org_node_parent ON org_node(parent_id);
CREATE INDEX idx_org_node_path   ON org_node(path);
CREATE UNIQUE INDEX unq_org_node_code ON org_node(code) WHERE code != '';

CREATE TABLE org_membership (
    id           TEXT NOT NULL PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    org_node_id  TEXT NOT NULL REFERENCES org_node(id) ON DELETE CASCADE,
    created_at   TEXT NOT NULL,
    UNIQUE(user_id, org_node_id)
);
CREATE INDEX idx_membership_user ON org_membership(user_id);
CREATE INDEX idx_membership_org  ON org_membership(org_node_id);

CREATE TABLE quota_grant (
    category TEXT NOT NULL DEFAULT 'base',
    id                   TEXT NOT NULL PRIMARY KEY,
    owner_type           TEXT NOT NULL,
    owner_id             TEXT NOT NULL,
    source_org_node_id   TEXT REFERENCES org_node(id),
    amount_microcents    INTEGER NOT NULL DEFAULT 0,
    used_microcents      INTEGER NOT NULL DEFAULT 0,
    grant_kind           TEXT NOT NULL DEFAULT 'recurring',
    valid_from           TEXT,
    valid_to             TEXT,
    priority             INTEGER NOT NULL DEFAULT 100,
    current_period_start TEXT,
    source_label         TEXT NOT NULL DEFAULT '',
    status               TEXT NOT NULL DEFAULT 'active',
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL,
    CHECK(owner_type IN ('user','org_node') AND owner_id <> ''),
    CHECK(status IN ('active','frozen','exhausted')),
    CHECK(amount_microcents >= 0 AND used_microcents >= 0),
    CHECK(valid_to IS NULL OR valid_from IS NULL OR valid_to > valid_from),
    CHECK((category='base' AND grant_kind='recurring' AND current_period_start IS NOT NULL)
       OR (category='topup' AND grant_kind='one_time' AND owner_type='user'
           AND amount_microcents > 0 AND valid_to IS NOT NULL))
);
CREATE INDEX idx_grant_owner  ON quota_grant(owner_type, owner_id);
CREATE INDEX idx_grant_source ON quota_grant(source_org_node_id);

CREATE TABLE user_model_access (
    id           TEXT NOT NULL PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    model        TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    UNIQUE(user_id, model)
);
CREATE INDEX idx_uma_user ON user_model_access(user_id);

CREATE TABLE model_preset (
    id                 TEXT NOT NULL PRIMARY KEY,
    name               TEXT NOT NULL DEFAULT '',
    description        TEXT NOT NULL DEFAULT '',
    created_by         TEXT NOT NULL DEFAULT '',
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL
);

CREATE TABLE model_preset_item (
    id           TEXT NOT NULL PRIMARY KEY,
    preset_id    TEXT NOT NULL REFERENCES model_preset(id) ON DELETE CASCADE,
    model        TEXT NOT NULL,
    UNIQUE(preset_id, model)
);

CREATE TABLE org_node_manager (
    id           TEXT NOT NULL PRIMARY KEY,
    org_node_id  TEXT NOT NULL REFERENCES org_node(id) ON DELETE CASCADE,
    user_id      TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at   TEXT NOT NULL,
    UNIQUE(org_node_id, user_id)
);
CREATE INDEX idx_node_manager_node ON org_node_manager(org_node_id);
CREATE INDEX idx_node_manager_user ON org_node_manager(user_id);
CREATE UNIQUE INDEX unq_active_key_user ON secret_keys(user_id) WHERE is_active = 1;
CREATE UNIQUE INDEX unq_grant_direct_base ON quota_grant(owner_type, owner_id)
 WHERE source_org_node_id IS NULL AND category='base' AND status IN ('active','exhausted');
CREATE UNIQUE INDEX unq_grant_org_base ON quota_grant(owner_type, owner_id, source_org_node_id)
 WHERE source_org_node_id IS NOT NULL AND category='base' AND status IN ('active','exhausted');

-- Temporary dispatch receipts. Closed exceptions retain their audit link.
CREATE TABLE settlement_intents (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id TEXT NOT NULL DEFAULT '' CHECK(length(trim(request_id))>0),
    user_id TEXT NOT NULL DEFAULT '' CHECK(user_id<>''),
    model_name TEXT NOT NULL DEFAULT '' CHECK(model_name<>''),
    upstream_model TEXT NOT NULL DEFAULT '',
    operation TEXT NOT NULL DEFAULT '' CHECK(operation IN ('chat','completion','embedding','responses','messages','invoke','invoke_stream')),
    response_mode TEXT NOT NULL DEFAULT '' CHECK(response_mode IN ('standard','stream')),
    route_ref TEXT NOT NULL DEFAULT '' CHECK(route_ref<>''),
    provider_request_id TEXT NOT NULL DEFAULT '' CHECK(length(provider_request_id)<=128),
    state TEXT NOT NULL DEFAULT 'pending' CHECK(state IN ('pending','review','closed')),
    reason TEXT NOT NULL DEFAULT '',
    owner_id TEXT NOT NULL DEFAULT '' CHECK(owner_id<>''),
    lease_until_ms INTEGER NOT NULL DEFAULT 0 CHECK(lease_until_ms>=0),
    gmt_create INTEGER NOT NULL DEFAULT 0 CHECK(gmt_create>0),
    gmt_modified INTEGER NOT NULL DEFAULT 0 CHECK(gmt_modified>0),
    is_deleted INTEGER NOT NULL DEFAULT 0 CHECK(is_deleted IN (0,1)),
    CHECK((state='pending' AND reason='' AND lease_until_ms>0)
       OR (state='review' AND reason IN ('expired','timeout','transport','read','incomplete','missing_usage','missing_price','storage','period') AND lease_until_ms=0)
       OR (state='closed' AND reason='unbilled' AND lease_until_ms=0))
);
CREATE UNIQUE INDEX unq_si_request ON settlement_intents(request_id);
CREATE INDEX idx_si_pending_lease ON settlement_intents(lease_until_ms,id) WHERE state='pending' AND is_deleted=0;
CREATE INDEX idx_si_review_time ON settlement_intents(gmt_modified,id) WHERE state='review' AND is_deleted=0;

-- One row per gateway-local day and model pair. No request or employee data.
CREATE TABLE prompt_review_daily_stats (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    day TEXT NOT NULL,
    model_name TEXT NOT NULL,
    reviewer TEXT NOT NULL,
    requests INTEGER NOT NULL DEFAULT 0 CHECK(typeof(requests)='integer' AND requests>=0),
    allowed INTEGER NOT NULL DEFAULT 0 CHECK(typeof(allowed)='integer' AND allowed>=0),
    observed_requests INTEGER NOT NULL DEFAULT 0 CHECK(typeof(observed_requests)='integer' AND observed_requests>=0),
    would_block INTEGER NOT NULL DEFAULT 0 CHECK(typeof(would_block)='integer' AND would_block>=0),
    skipped_requests INTEGER NOT NULL DEFAULT 0 CHECK(typeof(skipped_requests)='integer' AND skipped_requests>=0),
    blocked INTEGER NOT NULL DEFAULT 0 CHECK(typeof(blocked)='integer' AND blocked>=0),
    unclear INTEGER NOT NULL DEFAULT 0 CHECK(typeof(unclear)='integer' AND unclear>=0),
    failures INTEGER NOT NULL DEFAULT 0 CHECK(typeof(failures)='integer' AND failures>=0),
    rechecks INTEGER NOT NULL DEFAULT 0 CHECK(typeof(rechecks)='integer' AND rechecks>=0),
    calls INTEGER NOT NULL DEFAULT 0 CHECK(typeof(calls)='integer' AND calls>=0),
    input_tokens INTEGER NOT NULL DEFAULT 0 CHECK(typeof(input_tokens)='integer' AND input_tokens>=0),
    output_tokens INTEGER NOT NULL DEFAULT 0 CHECK(typeof(output_tokens)='integer' AND output_tokens>=0),
    cost_usd_microcents INTEGER NOT NULL DEFAULT 0 CHECK(typeof(cost_usd_microcents)='integer' AND cost_usd_microcents>=0),
    unknown_cost_calls INTEGER NOT NULL DEFAULT 0 CHECK(typeof(unknown_cost_calls)='integer' AND unknown_cost_calls>=0),
    duration_ms INTEGER NOT NULL DEFAULT 0 CHECK(typeof(duration_ms)='integer' AND duration_ms>=0),
    gmt_create INTEGER NOT NULL,
    gmt_modified INTEGER NOT NULL
);
CREATE UNIQUE INDEX unq_review_day_models ON prompt_review_daily_stats(day,model_name,reviewer);

PRAGMA user_version=1;
