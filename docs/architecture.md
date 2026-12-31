# TokReef architecture

[简体中文](architecture.zh-CN.md) · [Deployment](deployment.md)

The gateway runs as one Rust process with an embedded web console. The default build uses SQLite and process-local Moka caches. No external database, queue or cache server is required.

## Request paths

| Entry | Application boundary | Backing adapter |
| --- | --- | --- |
| Proxy authentication | `application/identity.rs` resolves credentials with a digest lookup on every authenticated call | SQLite active-key and employee join |
| Model invocation | `application/gateway.rs` coordinates model access and budget checks before forwarding | `infrastructure/upstream/` and `infrastructure/sqlite/gateway.rs` |
| Final usage | `application/settlement.rs` takes named token counts, records usage, deducts the budget and redacts diagnostic fields | SQLite usage and grant writes |
| Budget allocation | Platform and department handlers check their respective scopes and call `application/budget.rs` | SQLite grant service and its write transaction |
| Administration | `interfaces/` assembles routes alongside the existing per-feature HTTP handlers | Reporting, audit, model and identity stores |
| Configuration | `application/settings.rs` handles masking, credential reuse and the live configuration | `infrastructure/settings.rs` reads and persists TOML |

## Dependency rules

1. Keep program startup in `bootstrap/`. The executable calls the library once. Both HTTP listeners share the same live configuration, pool and cache instances. Background jobs start once per process.
2. Keep protocol details in `proxy/handler/` and `infrastructure/upstream/`. A streaming response must be forwarded incrementally. Do not hold a write transaction during upstream I/O.
3. Keep price arithmetic, quota period calculation, allocation constraints and individual debit decisions in `domains/`. Monetary values in usage and quota records use micro-cents even where usage field names end in `_cents`.
4. Declare persistence contracts in `application/ports.rs`, `application/access.rs` and `application/gateway.rs`. The SQLite adapter owns engine-specific SQL, row decoding, schema validation and transaction locking. Older repository and service module paths re-export SQLite helpers for compatibility with existing callers and fixtures. Prefer injected contracts in new code.
5. Use `state::GatewayState` and `state::PortalState` for the corresponding endpoints. Their dependency handles share the same runtime. The administration router retains the full application state.
6. Keep configuration credentials out of log fields and response DTOs. The representation of a saved secret is a mask. Reusing it is allowed only for the existing upstream URL.

## Schema versions

Migrations live in `migrations/<engine>/` and are compiled into the program. `infrastructure/sqlite/migrate.rs` lists them. The database records each applied version with a checksum in `_sqlx_migrations`. Startup creates an empty database, accepts an existing database only if its version, required tables and unique indexes match, and logs differences in ordinary lookup indexes. Upgrades happen only through the `migrate` command.

Model PATCH requests accept independent input and output prices in cents per million tokens, including zero. They can also update individual `cache_prices` fields. Omitted fields are preserved, explicit null restores the fallback, and an empty object requests clearing all three.

The admin API returns `can_change_currency` for disabled models without usage, pending calls or calls awaiting review. The update rechecks these conditions. A PATCH that changes `currency` must include both input and output prices in the new currency. Omitted cache prices revert to defaults. The console submits `expected_currency` with price edits. A mismatch rejects the entire edit with HTTP 409.

Never edit a released migration. Add the next numbered file, register it in `migrate.rs` and extend `tests/migrations.rs`.

## Replacing storage

SQLite is the only supported engine. `infrastructure/storage.rs` is the single place that selects one, takes the instance lock and returns `application::ports::Stores`. For a new backend, implement the storage contracts, add its own `migrations/` directory and select it there. The SQLite construction example lives in `infrastructure/sqlite/adapters.rs`. Implement the narrower model access and usage contracts separately. Do not branch on the selected driver inside protocol handlers.

A budget write must protect the relevant funding source throughout the read, capacity check and insert or update. Replacing a base allocation releases only the previous amount from the same source. Charge grants in expiry, priority and creation order. The SQLite adapter uses an immediate write transaction. A future MySQL implementation needs its own locking, migration, collation, migration rollback and concurrent allocation tests. Run the behavioral checks in `tests/architecture.rs` against every backend.

## Employee credentials

The `Credentials` port performs authoritative lookups and versioned account transitions. `KeyProtector` owns authenticated encryption and the local key files. Ordinary proxy requests never decrypt stored keys. Approval to use the portal is checked against the employee account version on every request. See [credential operations](employee-keys.md) for rotation and recovery.

## Replacing the cache

Provide two typed implementations of `application::cache::Cache` and assemble them as `Caches`. The Moka defaults are listed below.

| Data | TTL in seconds | Maximum entries |
| --- | ---: | ---: |
| Model enabled | 600 | 1,000 |
| Model pricing | 600 | 1,000 |

A single SQLite read transaction checks the employee version, global model status, explicit permission and balance. A cached value cannot authorize a call. Cache mutations are best effort and must not retry billing. A distributed adapter needs secure key derivation, namespace separation, invalidation across instances and an explicit policy for stale authorization. Never use raw API keys as Redis keys. Validate revocation behavior before enabling shared caches.

## Verification and limits

Build the web console first. Run `cargo test --locked`, `cargo build --locked` and the Playwright suite described in the README. Use disposable data for upgrade tests. Reopen an existing database twice and verify balances, account roles, schema compatibility and the original API routes.

Before dispatch, the gateway writes a receipt. Registration failure stops forwarding. On normal settlement, one transaction records usage, charges the budget at settlement prices and removes the receipt. The internal request ID prevents a second debit for the same settlement. A new HTTP request is a separate call. An interrupted request may need manual reconciliation against the provider bill. No automatic replay occurs.

Already admitted requests can exceed the remaining budget. Only one instance can use a database. MySQL, Redis and distributed coordination are outside this release.
