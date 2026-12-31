# Deploy TokReef

[简体中文](deployment.zh-CN.md) · [Security](security.md) · [Master keys](employee-keys.md)

Run one gateway per SQLite database. Use durable storage with working file locks and WAL synchronization. Two replicas cannot share a database. Separate databases give independent balances, sessions and limits.

## Choose a deployment

| Method | Configuration | Database | Key directory |
| --- | --- | --- | --- |
| [Native Linux](../README.md#run-locally) | ./config.toml | ./data/tokreef.db | ~/.config/tokreef/keys |
| [Docker Compose](../README.md#docker-compose) on the host | ./docker-data/config.toml | ./docker-data/tokreef.db | ./master-keys |
| Inside the container | /data/config.toml | /data/tokreef.db | /run/secrets/tokreef |

These are fresh-install defaults. The gateway checks an explicit --config file first, then /data/config.toml, ./config.toml and ./config/local.toml. Explicit paths must already exist. Run maintenance commands with the same environment, user and working directory as the service.

## Reusing an existing installation

Stop the previous service before starting `tokreef`. Back up the database, configuration and master keys separately. Keep the working directory and volume bindings, including the original host directories for Compose. On Kubernetes, set both `claimName` values to the existing volume claims. Set `database.path` to the existing database and `TOKREEF_KEY_DIR` to the matching key directory as seen by the process. Mount the existing keys at `/run/secrets/tokreef` for the container. Do not initialize replacement keys.

The gateway opens the configured database or the default file listed above. When moving an installation, set `database.path` and `TOKREEF_KEY_DIR` explicitly. Restore missing master keys before starting with an existing database.

## Integration settings

| Purpose | Names and examples |
| --- | --- |
| Environment variables | `TOKREEF_`, including `TOKREEF_KEY_DIR` and `TOKREEF_METRICS_TOKEN_SHA256` |
| Console and SSO headers | `X-TokReef-Session`, `X-TokReef-CSRF`, `X-TokReef-Proof`, `X-TokReef-Service-Token` |
| Browser cookies | `tokreef_session` holds the session ID and `tokreef_handoff` carries a single-use ticket |
| Metrics | `tokreef_`, for example `tokreef_proxy_requests_total` |
| Employee API keys | Model clients use the full key starting with `sk-tr-` |

Configure reverse proxies to preserve the required headers. Only trusted backends should set the service token. See [secure deployment](security.md).

## Native Linux

Use a dedicated non-root account. Install Node.js 22, npm, Rust 1.97, a C toolchain, pkg-config and OpenSSL development headers. Build from the repository root.

~~~sh
(cd web && npm ci --ignore-scripts && npm run build)
cargo build --release --locked
./target/release/tokreef --version
~~~

For a persistent service, copy the executable to a private working directory. Set TOKREEF_KEY_DIR to an absolute location separate from the database. On first startup allow the gateway to create the directory, or initialize it once using init-master-key if it already exists and is empty. Protect the directory with mode 0700 and the key files with 0600. Keep the working directory stable across restarts.

### Run from source

The optional launcher is designed for the x86_64 Linux GNU toolchain. Check for the x86_64-unknown-linux-gnu host in `rustc -vV` and verify the system library with `getconf GNU_LIBC_VERSION`. After the builds above run the following in the repository root.

~~~sh
./scripts/run-native.sh
~~~

The launcher prefers target/release/tokreef in a checkout. In the extracted native archive it uses the binary in the archive root. The working directory determines relative data and configuration paths. To select an existing file pass `--config /absolute/path/config.toml`. Check the configuration search order before initializing a new installation.

Only on glibc does the launcher set `MALLOC_ARENA_MAX=2` and `MALLOC_TRIM_THRESHOLD_=131072` for its child, preserving existing nonempty overrides. These limit the number of memory arenas and fix the trim threshold for releasable top chunks at 128 KiB. There is no hard cap on total memory. More threads can increase allocator contention. Verify with your own workload.

[Measured memory and latency](../BENCHMARK.md)

### Run with systemd

The [optional service example](../deploy/tokreef.service) uses the same settings. Create an unprivileged tokreef account, install the executable in /opt/tokreef and give that account a private writable directory at /var/lib/tokreef. Initialize from that directory as the service account with `TOKREEF_KEY_DIR=/etc/tokreef/keys` and the correct private directory permissions. Run once without --config and stop the foreground process after it generates the configuration. Confirm the file exists at /var/lib/tokreef/config.toml and adjust paths before enabling the unit. Preserve the original data, configuration, keys and service user when upgrading. Do not overwrite an existing unit.

The prebuilt Linux x86_64 GNU archive was tested on glibc 2.28. Native builds on newer systems may require newer libraries, so check compatibility before redistributing. On musl systems such as Alpine use Docker or a separate build. The glibc settings and memory results do not apply to musl. Launch the binary directly to bypass the script without any data migration.

## Compose

Follow the [first-start instructions](../README.md#docker-compose) as a non-root user. Use the same UID and GID for later Compose commands. The configuration and database live on a writable bind mount. The separate master key mount is read-only. An existing key file must never be replaced during a restart.

~~~sh
export TOKREEF_UID="$(id -u)" TOKREEF_GID="$(id -g)"
docker compose config --quiet
docker compose ps
curl -fsS http://127.0.0.1:8080/health
curl -fsS http://127.0.0.1:8081/health
~~~

Both endpoints should return OK. They check listener availability. Test an authorized model call separately. Sign in to http://127.0.0.1:8081 with admin and the generated auth.init_admin_password, then change it. Default file logs are in docker-data/logs. Do not post the config or debug logs in an issue.

For remote users, keep the admin listener private, terminate HTTPS at a trusted reverse proxy, preserve Host and set TOKREEF_PUBLIC_ORIGIN. Configure the exact allowed origins for private models, browsers and SSO as described in the [security guide](security.md). Metrics are disabled until TOKREEF_METRICS_TOKEN_SHA256 is configured.

## Kubernetes reference

[deploy/kubernetes.yaml](../deploy/kubernetes.yaml) is an example for a single instance. The image address is a placeholder. Replace it with your own tested image and pin its digest before use.

1. Provision two persistent volume claims in the deployment namespace. Use storage that supports SQLite locking. The tokreef-data claim needs a writable data subdirectory. The tokreef-keys claim needs a private keys subdirectory. Both must be owned by UID and GID 10001 with directory mode 0700.
2. Initialize the key directory once in a controlled environment using the same image and UID, or restore all original key versions. Preserve the 0600 permissions. The deployment mounts the keys read-only. Do not store the key bytes in YAML.
3. Keep replicas at one and the Recreate strategy. The internal service exposes only proxy port 8080. For local administration forward port 8081 from the deployment. Review scheduling, storage, network policies and resource limits in a test cluster before production.
4. Allow downtime for upgrades. Stop writers before migrating. The 60-second termination window must cover draining, pending review and the final flush. Increase it when increasing timeouts.

## Upgrade and recovery

Stop new traffic and wait for active calls. Back up a consistent SQLite snapshot, the configuration and all key versions separately. Test recovery in isolation. Never copy a live database file on its own. For a supported upgrade, build the new image first and run the following from the new checkout with the original mounts.

~~~sh
docker compose stop
docker compose run --rm --no-deps tokreef /app/tokreef migrate
docker compose run --rm --no-deps tokreef /app/tokreef doctor
docker compose up -d --no-build
~~~

Stop on any error. Unknown schemas require a separate migration plan. Check roles, key revocations, balances and unresolved calls against records since the backup before reopening access. If a rollback is necessary, reconcile later writes before restoring the matching database, configuration, keys and binary.
