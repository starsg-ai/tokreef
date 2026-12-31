# Secure deployment

[中文](security.zh-CN.md) · [Report a security issue](../SECURITY.md)

## Installation and recovery

Use an empty database for the first installation. The server compares the recorded schema version and refuses incompatible databases. It never upgrades an existing database on its own. Missing or altered required tables and unique indexes block startup. Ordinary lookup index differences are logged and allow startup. Check for them with the `doctor` command. Do not edit the version records manually. Back up a consistent SQLite snapshot separately from the key directory and configuration. After restoring in isolation, reconcile account revocations, roles and billing before allowing traffic. A restore can bring old permissions back.

Use a dedicated service account. On Unix protect configuration and secret files with mode 0600 or 0400. Protect data and key directories with 0700. Do not use symlinks. The generated administrator password is in config.toml. Change it after signing in. Changing the initial administrator's password clears the bootstrap password in the configuration. Existing accounts always come from the database. A blank bootstrap password cannot initialize an empty database.

The container uses an unprivileged account. Set TOKREEF_UID and TOKREEF_GID to the numeric owner of both mounted directories. Keep all other host files outside the build context. Run Compose behind a TLS reverse proxy that preserves Host. Native installs bind to loopback by default. Container ports are published on loopback only. Do not share the internal container network with untrusted clients.

## Deployment settings

| Name | Meaning |
|---|---|
| TOKREEF_CONTAINER | The image sets this to `1` to generate a new configuration with `/data/tokreef.db` and listeners on `0.0.0.0` inside the container. Leave it unset for native installs. Existing configuration files take precedence. |
| TOKREEF_PUBLIC_ORIGIN | Exact HTTPS origin of the console, including any nonstandard port, without a trailing slash. Leave empty only for local HTTP using localhost or a loopback literal. |
| TOKREEF_TRUSTED_PROXY_IPS | Comma-separated literal TCP peer addresses allowed to supply a verified SSO identity. Empty denies header login. Remove all client identity headers at the reverse proxy before setting a verified one. |
| TOKREEF_MODEL_ORIGINS | Exact origins for private or HTTP model destinations. Public HTTPS works without entries. Keep HTTP restricted to isolated development networks. |
| TOKREEF_SSO_ORIGINS | Exact allowed identity exchange origins, including HTTPS. No entries by default. Model and SSO exceptions are independent. |
| TOKREEF_PROXY_ORIGINS | Comma-separated browser origins for the model proxy. Empty by default. The management interface uses same-origin requests. |
| TOKREEF_METRICS_TOKEN_SHA256 | SHA-256 hex digest of a dedicated high-entropy monitoring token. Send the token as a bearer credential. Keep metrics on a private network. Unset disables access. |
| TOKREEF_UPSTREAM_KEY_FILE, TOKREEF_CLAUDE_KEY_FILE, TOKREEF_JWT_SECRET_FILE | Optional absolute paths to individual read-only secret files. Pass the variables explicitly into the container and mount those paths separately. Restart after rotation. Use at least 32 random bytes for the JWT secret. Remove old file-based copies from the TOML file after verification. |
| TOKREEF_EMPLOYEE_RPM, TOKREEF_EMPLOYEE_INFLIGHT, TOKREEF_MAX_INFLIGHT | Per-employee rolling minute limit, per-employee concurrent requests and instance concurrency. Defaults are 60, 4 and 64. The streams hold permits until the response is dropped. |
| TOKREEF_MAX_BODY_MB | Largest model request in MB, 32 by default and at most 1024. Larger requests receive 413. Bodies are held in memory, so allow for this size times TOKREEF_MAX_INFLIGHT. Raise the limit of the reverse proxy as well. |
| TOKREEF_FORWARD_CLIENT_ID | Set to 1 to let the upstream recognize individual employees. See below. |
| TOKREEF_KEY_DIR, TOKREEF_KEY_VERSION, TOKREEF_SSO_CALLER_SHA256 | Employee master-key directory, active key number and service credential digest for authorized key exchanges. See [key operations](employee-keys.md). |

The model upstream receives the request body, X-Request-ID and, if the client sent them, the session identifiers X-Claude-Code-Session-Id, X-Session-Id and Session-Id. Claude requests also carry anthropic-version and any anthropic-beta from the client. Employee keys are never sent. With TOKREEF_FORWARD_CLIENT_ID=1 it also receives X-Client-Id, the MD5 of the employee key, and any X-Session-Token from the client. X-Client-Id stays the same until the key is rotated, so the upstream can link all requests of one employee.

Use explicit scheme, host and port for exceptions. The outbound policy validates the actual resolved addresses before connecting, disables automatic redirects and ignores ambient proxy variables. Keep model keys and identity provider credentials separate. Review SSO forwarded header names and allow only the exact headers the identity provider requires. Keep redirects and logout pages on trusted origins.

## Authentication

The console and employee portal use the HttpOnly cookie `tokreef_session`. Browser writes require the session-bound `X-TokReef-CSRF` header and origin validation. Sessions last at most eight hours or the configured token lifetime, whichever is shorter. Administrators have a 30-minute idle timeout. Restart or eviction requires another sign-in. Password and account status changes invalidate prior administrator tokens. Employee credentials retain independent revocation.

External same-origin login pages set X-TokReef-Session to handoff on POST /admin/v1/auth/login and navigate to /auth/callback. The `tokreef_handoff` cookie carries a single-use ticket that expires after 60 seconds. The console stores language preferences in `tokreef_lang`. Never store tokens in local storage.

Scripts may use bearer login without browser cookies. Do not combine authentication methods. Before changing system configuration, restarting, modifying auditors or branding, POST /admin/v1/auth/confirm with the current super administrator credential and a JSON body containing password, method (uppercase) and path (the exact request path). Put the returned proof in X-TokReef-Proof on the matching change within 60 seconds. Confirm each change separately. The embedded interface does this automatically.

## Operating limits

Request logging is off by default. Enable only necessary metadata. Temporary debug capture may include confidential content for 15 minutes. Existing logs remain subject to retention. Restrict access to logs, database backups and downloads. Logo and favicon uploads accept PNG, JPEG or WebP up to 1 MiB and 2048 × 2048 pixels, and are re-encoded as PNG. Narrow large exports to at most 10,000 rows.

Anti-distillation checks help detect and deter misuse. They can miss requests or flag legitimate ones. Do not rely on them as a security boundary. Keep access controls and model permissions in place even when enforcement is on.

**Check enforcement before upgrading.** A configuration with a `[review]` section but no `enforcement` field now observes requests. If you rely on blocking, set `enforcement = "enforce"` explicitly before starting the gateway. Invalid values fail configuration loading.

Both masking policies redact recognized TokReef session credentials in text sent for previews, primary review and fallback review. This includes standalone `tokreef_session` and `tokreef_handoff` assignments and the `X-TokReef-Proof` and `X-TokReef-CSRF` headers. Remove confidential material before submitting prompts. The model provider still receives the original content.

Privacy first masks recognized passphrases, configuration values and command-line secrets. A field name alone does not cause a rejection. Category hints can lose context. Review first can preserve prose after a line-leading `password:` or `密码：` label. Primary and fallback reviewers may see long passphrases and short passwords embedded in longer sentences. Verify the recipients, scope and retention before enabling it. A plain password label can also be valid YAML. Neither policy can identify every secret. Previews use the current form values. Saving applies the policy to new requests. Inputs estimated at 64 KiB or more use a bounded blocking pool with at most four concurrent scans. Scanning still finishes before forwarding. Remove secrets at the source whenever possible.

### Handling overload

Proxy POST authentication uses its own nonblocking pool sized by TOKREEF_MAX_INFLIGHT. Global and employee limits still apply after authentication. All model dispatches use the same FIFO registration gate, including disabled protection, local rules, cache hits, observation and enforcement. The global inflight cap bounds admitted requests. Up to eight callers (or the instance cap if lower) enter registration at a time. Additional requests may wait at the gate. Settlement capacity, registration slots and writer handoff share **100 ms** of waiting time. A timeout returns 503. An active database write, access checks, review and inference have separate timing.

Compose allows 60 seconds for shutdown. Stop incoming traffic first. The gateway waits up to 30 seconds for business requests, then drains background observations and flushes counters. Increase the grace period for longer review limits to cover all three steps. Forced termination can lose unflushed counters.

| Response | Action |
|---|---|
| 429 rate_limited | Respect Retry-After. Covers the employee window, concurrent calls and the global limit. |
| 429 quota_exceeded | Check funding before sending more requests. |
| 503 gateway_busy with error.forwarded set to false | This attempt did not reach the upstream. Respect Retry-After (one second), add jitter and cap retries. Avoid retries at multiple layers. |
| 503 policy_unavailable | Check database health, policy and pricing. Do not assume every 503 indicates overload. |
| 422 settlement_pending or an interrupted stream | Check the receipt and provider bill before any new call. Never replay an uncertain charge automatically. |

An admitted attempt counts toward the employee minute window even if registration is later refused. A refusal before dispatch incurs no upstream cost. Once dispatched, requests retain the original settlement and reconciliation rules. Limits are local to each instance. Concurrent calls can exceed the remaining budget.

Inspect tokreef_admission_waiters, tokreef_admission_oldest_wait_seconds, tokreef_proxy_busy_total, tokreef_proxy_limited_total and tokreef_dispatched_inflight on the protected metrics endpoint. Compare tokreef_registration_slot_wait_seconds, tokreef_dispatch_queue_seconds, tokreef_registration_write_seconds (standalone batches), tokreef_settlement_writer_wait_seconds and tokreef_settlement_commit_seconds. tokreef_proxy_headers_seconds ends when response headers are available, while tokreef_proxy_body_lifetime_seconds includes downstream backpressure. Reconcile tokreef_registration_abandoned_total and tokreef_settlement_review_total with actual receipts. Report successful throughput, rejected calls and client scheduling delay separately.

### Investigating slow settlements

Read the protected metrics endpoint at regular intervals. Correlate the same time windows with host storage latency, CPU throttling, the load generator's actual dispatch times and the counts of successful, limited and busy requests.

| Metric | Interval |
|---|---|
| tokreef_settlement_writer_wait_seconds | Waiting for the application writer |
| tokreef_settlement_write_seconds | Holding the application writer, including the database calls below |
| tokreef_settlement_pool_wait_seconds | Acquiring a connection |
| tokreef_settlement_begin_seconds | Opening the immediate transaction, including permitted lock retries |
| tokreef_settlement_statements_seconds | Processing the receipt, quota and usage before optional registrations |
| tokreef_shared_registration_seconds | Taking and inserting a nonempty batch under a savepoint |
| tokreef_settlement_commit_seconds | Awaiting the transaction commit result from the driver |
| tokreef_settlement_post_commit_seconds | Work after the driver returns, including any successful reconciliation and notifications |
| tokreef_settlement_commit_errors_total | Driver commit errors before outcome verification |

The commit timer used to include notifications. It now stops before them. This interval can include a WAL checkpoint and task scheduling. It cannot isolate a physical disk flush. Standalone registrations use tokreef_registration_write_seconds. Never sum nested timings or percentiles. A commit error is not proof of a failed debit. Reconcile by internal request ID before taking action.

Check the file-backed database after the first read on each connection. Preserve WAL mode and FULL synchronization. Use a disposable copy for storage comparisons and interruption tests. WAL file length alone cannot measure checkpoint backlog. A passive checkpoint can write pages, so do not run one merely to collect statistics on each request. Keep the live database on durable, local storage and measure it under the intended deployment conditions.

## Monitoring limits

The gateway reads `TOKREEF_METRICS_TOKEN_SHA256` once at startup. An absent, empty or malformed setting leaves the Prometheus recorder disabled and returns 404 on the admin `/metrics` route. Use exactly 64 lowercase hexadecimal characters. Restart after changes. Invalid values produce a single warning without revealing the value. Send the original monitoring token over HTTPS. Missing or incorrect credentials return 404.

- Counts and duration sums accumulate for the process lifetime and reset on restart. Usage, budget accounting and daily review totals work independently.
- Durations go directly into fixed bins. The gateway never waits for a scraper to drain raw samples. Process quantiles use the current and two prior 20-second intervals, covering roughly 40–60 seconds. After a long gap the totals remain cumulative, but expired samples no longer affect current quantiles. An empty window returns zero.
- Read `tokreef_review_round_seconds{quantile="0.95"}` directly. Quantiles are estimates with 32 bins per doubling. Durations below one microsecond or above roughly 4,295 seconds use boundary bins. Do not average quantiles across instances.
- Each process retains at most the first 256 distinct model labels, up to 128 UTF-8 bytes each. Empty, longer, excess and reserved `__other__` names share the `__other__` label. The set resets on restart. Model counters share 4,096 detailed combinations, then aggregate by family into reserved combinations. Model and internal duration series have separate budgets totaling 320. Model configuration, access control, billing and CSV data keep their original dimensions.
- `tokreef_metrics_merged_total` counts merged metric registrations. `tokreef_metrics_dropped_total` counts registrations omitted from monitoring. Neither counts failed requests. If they grow, check model names, label combinations and instrumentation changes.
- One snapshot can be generated at a time. Overlapping scrapes can reuse a snapshot up to one second old. Without a recent snapshot they receive 503 and `Retry-After: 1`. Output over 4 MiB returns 503 without partial text. Monitoring overload never retries a model call or changes a debit.
