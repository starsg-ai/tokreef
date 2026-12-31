# <img src="web/public/favicon.png" width="36" alt=""> TokReef

[简体中文](README.zh-CN.md) · [Apache-2.0](LICENSE) · Built by [Starsg](https://starsg.ai/)

**TokReef is an open-source, self-hosted AI gateway for teams.** Issue individual API keys, delegate budgets to department leads and give auditors read-only access to usage and charges. TokReef records billable requests before forwarding, so you can reconcile interrupted calls with your provider.

A single Rust binary serves OpenAI-compatible APIs, Claude Messages and a web console in English and Simplified Chinese. It uses SQLite and runs without Redis or an external database.

[Docker Compose](#docker-compose) · [Run from source](#run-locally) · [Connect a model](#connect-an-upstream) · [Benchmarks](#benchmarks) · [FAQ](#faq)

![TokReef dashboard showing request volume and usage by model with sample data](docs/images/dashboard-en.png)

<details>
<summary>View department budgets and review settings with sample data</summary>

![Department budget allocations in TokReef](docs/images/budgets-en.png)

![Hybrid review settings and the privacy warning for review-first masking](docs/images/review-en.png)

</details>

<details>
<summary>On this page and in the docs</summary>

- [Why TokReef](#why-tokreef) · [Choosing a gateway](#where-it-fits)
- [Docker Compose](#docker-compose) · [Build locally](#run-locally) · [Client endpoints](#connect-an-upstream)
- [Budgets and model access](#budgets-and-model-access) · [Anti-distillation protection](#anti-distillation-protection)
- [Settlement](#settlement-and-offline-upgrades) · [Unresolved calls](#unresolved-calls) · [Database upgrades](#upgrade-the-database)
- [Benchmarks](#benchmarks) · [FAQ](#faq) · [Security](#security-and-deployment) · [Tests](#tests) · [License](#license)
- [Architecture](docs/architecture.md) · [Deployment](docs/deployment.md) · [Release checks](docs/release.md) · [Changelog](CHANGELOG.md)

</details>

## Why TokReef

Suppose Engineering and Support share a provider account. To try a higher-cost model, give only the engineers access and issue them top-ups that expire in a week. Support keeps its existing budget. The provider key stays on the gateway.

| Team need | What TokReef does |
| --- | --- |
| Onboard employees | Issue [individual API keys](docs/employee-keys.md), import accounts from CSV or connect single sign-on (SSO). A revoked key fails its next authentication check. |
| Delegate spending | Fund employees directly or allocate budgets through a department hierarchy. Managers can assign model presets and time-limited top-ups. |
| Reconcile a provider bill | Export usage and charges as CSV. Track cache reads, 5-minute writes and 1-hour writes separately. Auditors can inspect records without permission to change them. |
| Investigate a dropped connection | TokReef records each billable request before forwarding, commits usage and charges together, and flags uncertain outcomes for review. |
| Evaluate prompt review | Start with local rules in observation mode. Measure how many requests would be blocked, then choose which models to protect and whether to enforce the rules. |

**Deployment limit** — Run one gateway process per SQLite database. Multiple replicas cannot share a budget. See the [architecture](docs/architecture.md).

### Where it fits

These LLM gateways overlap in scope. The table highlights a use case for each.

| Primary need | Start with |
| --- | --- |
| Delegating department budgets and reconciling employee spending on one host | [TokReef](#budgets-and-model-access) |
| Routing across model deployments with load balancing, retries and fallbacks | [LiteLLM](https://docs.litellm.ai/docs/) |
| Managing provider channels, access tokens and models across OpenAI, Claude and Gemini APIs | [New API](https://github.com/QuantumNous/new-api) |

## Quick start

Choose Docker Compose or a local build. Run commands from the repository root. Both options start the [console](http://127.0.0.1:8081) on port `8081` and the model proxy on port `8080`.

**Use an empty database for a fresh install.** The gateway refuses unknown schemas. Back up the master keys separately from the database. See [employee key storage and recovery](docs/employee-keys.md).

### Docker Compose

Run as a non-root user. Initialize the key directory once on a fresh install. For an existing deployment, restore the correct key directory instead of generating a new one.

```sh
export TOKREEF_UID="$(id -u)" TOKREEF_GID="$(id -g)"
mkdir -m 700 docker-data master-keys
docker compose build
docker run --rm --user "$TOKREEF_UID:$TOKREEF_GID" -e TOKREEF_KEY_DIR=/keys -v "$PWD/master-keys:/keys" tokreef-local:1.0.0 /app/tokreef init-master-key
docker compose up -d --no-build
```

The default Compose file publishes both ports on loopback. It mounts `./docker-data` at `/data` for configuration, logs and the database. Use separate data directories for Docker and native deployments.

Keep `TOKREEF_UID` and `TOKREEF_GID` set for later Compose commands or export them again in a new shell. See [deployment and recovery](docs/deployment.md).

Sign in as `admin` with `auth.init_admin_password` from `docker-data/config.toml`. Change it in the account menu, then [connect an upstream](#connect-an-upstream).

### Run locally

Use Node.js 22, npm and Rust 1.97. See [native Linux prerequisites](docs/deployment.md#native-linux) for system dependencies. The Rust build embeds the web assets, so build the console first.

```sh
(cd web && npm ci --ignore-scripts && npm run build)
cargo run --locked
```

On a fresh checkout with no existing configuration, the service generates `config.toml` and a random admin password. Open [the console](http://127.0.0.1:8081), choose admin login, and sign in as `admin` with the value of `auth.init_admin_password`. Change the password from the account menu. Keep the configuration private.

The proxy listens on `127.0.0.1:8080`. If either port is busy, edit `server.proxy_addr` and `server.admin_addr` in the generated file and restart. Use `--config <path>` to select an existing configuration explicitly.

On x86_64 Linux with glibc 2.28 or later, you can opt into the memory-saving launcher. After building the console, run `cargo build --release --locked` and then `./scripts/run-native.sh` from the repository root. The launcher applies allocator settings only to the new process. Direct binary launches, existing services and Docker retain their current behavior. See [native deployment](docs/deployment.md#native-linux).

### Connect an upstream

1. In **System Config**, enter the provider key and the origin. For `https://gateway.example/v1/chat/completions`, use `https://gateway.example`. For Claude Messages, configure a separate Claude upstream or use a default upstream that supports `/v1/messages`.
2. Add a model, set its prices and enable it. If its provider name differs, set the upstream model ID.
3. Create an employee and confirm the monthly budget and model list. Give the client the full `sk-tr-` employee key. For an OpenAI-compatible client, set the base URL to `http://127.0.0.1:8080/v1`.

| Client | Proxy endpoints | Employee credential |
| --- | --- | --- |
| OpenAI-compatible | `/v1/chat/completions`, `/v1/responses`, `/v1/embeddings` | `Authorization: Bearer <key>` |
| Claude Messages | `/v1/messages` | `x-api-key: <key>` |

The upstream must support the selected API. Check the [deployment guide](docs/deployment.md) before connecting remote clients.

In another terminal, verify both listeners. Set `TOKREEF_EMPLOYEE_KEY` securely to a test employee key. The third request checks personal usage without calling a model. Never use an admin password or provider key here.

~~~sh
curl -fsS http://127.0.0.1:8080/health
curl -fsS http://127.0.0.1:8081/health
curl -fsS -H "Authorization: Bearer $TOKREEF_EMPLOYEE_KEY" http://127.0.0.1:8080/v1/me/usage
~~~

Both health checks should return `OK`. A successful usage request verifies the employee key. It does not test provider connectivity.

<details>
<summary>Model management and Claude cache pricing</summary>

Test Connection only queries the upstream `/v1/models` endpoint. It does not import models or prices. If the endpoint returns 404, 405 or 501, the console reports an unverified connection. Check the URL and API key before saving.

When adding a model in **Models**, choose USD (default) or CNY for all input, output and cache prices. To correct the currency, disable the model first. It must have no usage records, pending calls or calls awaiting review. Re-enter both input and output prices. Blank cache prices revert to the defaults. CNY charges are converted to USD at the settlement exchange rate for budget deductions.

For Claude’s 1-hour cache, set the 1-hour write price. A blank value falls back to the 5-minute rate.

</details>

## Benchmarks

Two 30-minute runs used the same GNU/Linux x86_64 binary, SQLite on the system disk and a simulated upstream at 100 requests per second. These measurements exclude real model inference time.

| Startup mode | Median process memory (PSS) | P95 latency | HTTP 503s per 180,000 requests |
| --- | ---: | ---: | ---: |
| Direct (default) | 178.24 MiB | 9.603 ms | 0 |
| Optional memory-saving launcher | 26.83 MiB | 9.821 ms | 11 |

All 11 timeouts occurred in one second during registration, before forwarding. No employee was charged for them. Disk conditions varied between runs, so the tests cannot isolate the effect of the launcher. See [test conditions, concurrency and recovery results](BENCHMARK.md).

## FAQ

### Can I use TokReef without Redis or PostgreSQL?

Yes. A single process uses SQLite and in-memory caches. Run one instance per database, including on Kubernetes. Separate instances with separate databases have independent budgets and sessions.

### Can a department manager control who uses a model?

Yes. Managers can assign a model or a preset to employees they manage. A public catalog entry alone grants no access. SSO creates an identity without automatically granting a budget or model access.

### Can concurrent requests exceed a budget?

Yes. Multiple calls may pass the balance check before the first one settles. TokReef records overage in the debit. Check [settlement](#settlement-and-offline-upgrades) before reconciling a bill.

### Does prompt review send data to another provider?

New installations run local rules in observation mode. The selected model provider receives the original request. Turning on AI review can send selected content to an additional service. Read the [masking options](#review-input-masking) before enabling it.

### Should I retry after an interrupted stream?

Check [unresolved calls](#unresolved-calls) and the provider bill first. A new HTTP request can create a second charge even if you reuse a client request ID.

## Budgets and model access

- **Quick setup** lets a super administrator confirm a monthly amount (initially USD 500) and a snapshot of enabled models. Review headcount and total before importing a CSV. Template edits and newly enabled models do not expand existing grants.
- **Organization setup** starts with a funded root. Allocate through parent departments to members. Account-only creation, organization imports and SSO grant no automatic budget or models. Joining a department preserves direct funding.
- **Handover** reserves department capacity now and replaces direct funding at the next reset. Cancel before the change takes effect or explicitly combine both sources immediately. Updating a monthly amount preserves usage.
- **Settlement** adds the positive balances of individual grants and charges the earliest expiry first. Expired top-ups retain department capacity until voided. In-flight requests may exceed the remaining balance.

### Troubleshooting

| Response | What to check |
| --- | --- |
| 401 | Verify the employee key and account status. |
| 404 | Check whether the model is enabled and assigned to this employee. |
| 429 | Check the balance for `quota_exceeded`. For `rate_limited`, check request rate and concurrency, then respect `Retry-After`. |
| 503 | Check the error code and whether the request was forwarded before retrying. See [handling overload](docs/security.md#handling-overload). |

## Anti-distillation protection

Anti-distillation checks help detect and deter misuse. They can miss requests or flag legitimate ones. Do not rely on them as a security boundary.

Protection is on by default. Change it in **System Config → Security** or set `anti_distillation_enabled` under `[security]` in `config.toml`. Console changes apply to new requests immediately. In **Models**, choose **Inherit**, **Force on** or **Force off**. New models inherit the default. Set all models to Inherit if the global switch should control every model.

Choose enforcement and detection separately in **System Config → Security**. Fresh installations default to **Observe + Local rules** without sending review data to a third party. Observe logs findings and failures while normal access and billing still apply. AI observation starts in the background after the business upstream returns response headers. The client does not wait for the verdict. Omitting `[review]` or its `enforcement` field selects observation, including when you configure only the reviewer. To block requests, choose **Enforce** or set `enforcement = "enforce"` under `[review]`.

Hybrid routes suspicious text and enabled image checks to a reviewer. A standalone “continue” does not trigger review. History references can expand a review when there is evidence of risk. Full AI checks eligible generation inputs. Embeddings always use local rules. Rules can miss paraphrases and can flag legitimate technical discussions.

### Configure a reviewer

- Configure a text reviewer using Jev SystemOne, Google Decisions or an OpenAI-compatible endpoint. Supply a base URL and model or explicitly reuse the upstream. An optional fallback handles primary service failures once. An explicit rejection is final. Enable Google Decisions separately to inspect images.
- Choose a general or Gemini-specific profile per model. Each reviewer supports independent criteria in both languages. The review language is independent of the interface. Probes and saving AI settings may incur review charges. Use synthetic preview input.
- Authorize the recipients before enabling AI. Selected input can include system instructions, previous replies and tool output. Sensitive field checks cannot identify every secret. Image inspection is opt-in and limited to bounded inline PNG, JPEG and WebP data. The gateway never downloads remote media for inspection.

### Review input masking

- Choose **System Config → Security → Review input masking**. The same setting applies to previews, primary review and fallback. Saving a change invalidates prior review coverage.
- **Privacy first** is the default (`redaction = "privacy_first"` under `[review]`). Suspected passphrases are masked. A recognized risk in a masked value leaves a category hint. The reviewer can miss intent if no signal matches.
- **Review first** (`redaction = "review_first"`) can retain prose after a plain line-leading `password:` or `密码：` label. At least six English words or twelve consecutive Han characters qualify. Short standalone values remain masked. **Primary and fallback reviewers may receive long passphrases and short passwords embedded in longer sentences. Use only approved, trusted endpoints.** Hybrid still screens for risk first. Use Full AI to review all eligible inputs.
- Both masking policies redact the values of `X-TokReef-Proof`, `X-TokReef-CSRF`, `tokreef_session` and `tokreef_handoff` when pasted as headers or assignments, even without a surrounding Cookie header.
- Both modes protect recognized tokens, cookies, private keys, connection strings, credentials in curl, MySQL and redis-cli commands, `=>` assignments, literal defaults in `getenv`, Laravel `env` and `process.env`, and XML fields such as `<dbPassword>`. Configuration assignments and quoted keys remain protected. The business provider receives the original input. Use only synthetic preview data.
- In Enforce mode, blocked requests return 403 with `error.request_id` for looking up the rule in gateway logs. Diagnostics omit prompt content. For other failures, unsplittable capacity errors return 400 and an unavailable reviewer returns 503. None reach the business model or debit the employee. Incremental checks reuse verified local digests. An unclear result may trigger a full recheck with the same provider.

<details>
<summary>Review timeouts, concurrency and request limits</summary>

Fresh `[review]` defaults are below. The initial reviewer protocol is OpenAI Compatible. Configure a provider and model before enabling AI.

| Parameter | Default | Scope |
|---|---:|---|
| enforcement | observe | observe or enforce |
| max_inflight / queue_capacity | 32 / 64 | Concurrent and queued reviewer calls per instance |
| total_ms / primary.timeout_ms | 10000 / 3000 | Entire review including queues, rechecks and fallback / each call after admission |
| concurrency / max_calls | 2 / 64 | Parallel batches / maximum reviewer calls per request |
| primary.max_bytes | 131072 | Bytes per batch including template and protocol framing |

</details>

### Review statistics

Open **Dashboard → Daily review statistics** to see allowed, blocked and **would block** counts without Prometheus. The would-block rate is the share of completed observations that enforcement would reject. Measuring false positives requires labeled examples.

<details>
<summary>Counting rules, background jobs and monitoring</summary>

Counters use the gateway day, protected model and reviewer protocol/model. The final reviewer owns the request outcome. Each reviewer accounts for its own calls. Previews are separate. Cost estimates use US cents per million tokens. Missing rates or usage are unknown costs. An observed finding counts as allowed and as **would block**, never as an actual block. The would-block rate divides findings by completed observations, including local decisions and unclear verdicts that enforcement would reject. Failures, skips, previews and cache hits do not contribute. An empty denominator displays “—”.

Background jobs are bounded by the concurrent call limit plus queue capacity and a separate 64 MiB input budget per instance. Saturation, input budget exhaustion and stale queued settings are counted as skips. Graceful shutdown waits for observers before flushing. Interrupted jobs are not replayed after a crash.

SQLite receives up to 64 daily rows per transaction every minute and on graceful shutdown. Reads include pending increments. Crashes and persistent write failures may lose unflushed counters. Employee settlement is independent. No review detail or prompt body is stored in this table. Business request logging is configured separately.

The admin `/metrics` endpoint is disabled unless `TOKREEF_METRICS_TOKEN_SHA256` is configured. With the dedicated bearer token, read `tokreef_review_round_seconds{quantile="0.95"}` for the process estimate without a separate Prometheus server. It cannot reconstruct historical percentiles from daily totals. The endpoint also exposes `tokreef_review_round_seconds`, `tokreef_review_http_seconds` and `tokreef_review_writer_wait_seconds`.

With monitoring disabled, the gateway collects no Prometheus metrics. Usage, billing and daily review totals still work. When enabled, fixed-size summaries aggregate durations as they arrive without storing individual samples between scrapes. Up to 256 model names have separate monitoring labels. See [monitoring limits](docs/security.md#monitoring-limits).

</details>

## Settlement and offline upgrades

Charges use the price and exchange rate at settlement. Changes can affect calls already in flight. Each new dispatch receipt records the model sent upstream.

Cache reads, 5-minute writes and 1-hour writes are priced separately. Zero means free. Blank cache read and 5-minute write prices use the input price and global ratios.

A normal charge and its usage record commit together. A repeated delivery of the same internal request ID cannot debit the account again. Sending a new HTTP request creates a separate call. The console and CSV expose settlement status, reason, USD due, USD debited and overage. Overage is included in the debit. Stored amounts and CSV reconciliation fields use microcents (100,000,000 per USD). Historical amounts have no verified debit. Missing usage or pricing requires review. A missing eligible grant leaves the known amount due and zero debited. Reconcile these rows with the provider before taking action.

<details>
<summary>How a billable request moves through TokReef</summary>

~~~mermaid
flowchart LR
    A[Employee client] --> B[Check identity and budget]
    B --> C[Review policy and dispatch receipt]
    C --> D[Model provider]
    D --> E[Usage and debit]
    C --> F[(SQLite)]
    E --> F
    G[Console and auditors] --> F
~~~

In observation mode, AI review runs in the background after the provider returns response headers. See [request paths](docs/architecture.md#request-paths).

</details>

### Unresolved calls

Before sending a billable request the gateway records a dispatch receipt in SQLite. It checks access again before sending. Registration failure stops dispatch. When a final charge is available, one transaction writes the usage record, applies the debit and removes the receipt. Normal replies and recognized stream completion events wait for this decision. Streaming content already delivered cannot be recalled. A client disconnect or crash can leave a receipt without trustworthy usage.

When requests are queued, the writer can include up to 16 new receipts in a single existing settlement commit. A savepoint isolates receipt conflicts. No queued request can be sent until the enclosing transaction commits. No more than one completed call is charged per transaction.

Open **Usage Records → Unresolved calls** to review receipts. An expired lease means the result is unknown. The provider may never have received the request. Check the provider bill before resending. The gateway does not automatically replay requests or charge unknown usage. HTTP 422 with settlement_pending includes an internal reference. A fresh HTTP request is a separate call, even with the same client request ID.

Auditors have read-only access. A super administrator may confirm an unbilled call with a billing case reference and password confirmation. Closing the receipt and writing the audit entry are atomic. Do not enter secrets as evidence. Receipts retain no prompts, credentials or response bodies. The route fingerprint identifies the destination URL, not a billing account. A provider ID may be absent.

Leases last 120 seconds. The gateway checks for expired receipts every 15 seconds and renews active long requests every 30 seconds when necessary. Stop incoming traffic before shutdown and allow time for business requests, background review and a final counter flush. Compose defaults to a 60-second grace period. Reconcile unresolved calls before switching databases.

### Upgrade the database

First startup initializes an empty database from `0001_initial.sql`. An existing database must have a matching migration history. Startup checks the recorded version, required tables and unique indexes without modifying the existing schema. Missing or altered required tables or unique indexes block startup. Ordinary lookup index differences are logged. If the version is older, it exits and asks for `migrate`.

1. Stop the gateway and all other writers.
2. Take a consistent SQLite backup that includes committed WAL contents. Test restoring it. Protect the master keys and configuration separately.
3. Run the upgrade with the new program, then check the result.

```sh
tokreef --config /absolute/path/config.toml migrate
tokreef --config /absolute/path/config.toml doctor
```

With Compose, stop the service and use `docker compose run --rm tokreef /app/tokreef migrate`.

All pending steps are applied in one transaction. A failure leaves the database as it was. Running the command again is harmless. Ordinary index differences remain visible in `doctor` but do not block upgrades. No charges or dispatches are replayed. The old program cannot read the upgraded schema. For important data, rehearse on a copy and compare counts, amounts by currency and balances. After new writes, reconcile the changes before restoring any backup.

`doctor` checks integrity, tables, indexes and employee keys without changing anything. It exits with an error when it finds a problem. Your own indexes, views and backup tool tables are listed as notes and do not affect startup.

Only one gateway can use a database. A second process exits with an error because limits and sessions are kept in memory. The lock uses a `.lock` file next to the database, which can stay in place after shutdown.

## Security and deployment

TokReef uses `TOKREEF_` for environment variables, `X-TokReef-` for custom console and SSO headers, and `tokreef_` for metrics. Employee keys start with `sk-tr-`. See [integration settings](docs/deployment.md#integration-settings).

Read the [secure deployment guide](docs/security.md) and [security policy](SECURITY.md). Change the initial password after login. Configure the HTTPS origin, private model exceptions and trusted SSO sources before enabling remote access. Debug capture defaults to off. Back up keys, configuration and the database separately.

## Tests

[Build the console](#run-locally) first. The browser suite starts a temporary gateway on `127.0.0.1:18081` with an isolated database.

```sh
cargo test --locked -- --test-threads=4
cargo build --locked
(cd web && npx playwright install chromium && npm run e2e)
```

See the [contributing guide](CONTRIBUTING.md) and [release checks](docs/release.md).

## License

Copyright 2026 Starsg. Original project code is available under Apache-2.0. Third-party software, data and brand assets retain their respective terms.

[Apache-2.0](LICENSE) · [NOTICE](NOTICE) · [Third-party notices](THIRD_PARTY_NOTICES.md) · [Trademarks](TRADEMARKS.md)
