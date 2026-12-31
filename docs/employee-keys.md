# Employee API keys

[简体中文](employee-keys.zh-CN.md) · [Deployment](deployment.md)

TokReef issues employee keys with the prefix `sk-tr-` followed by 64 hexadecimal characters (32 random bytes). The admin list shows only the prefix and the first six of those characters. Clients need the full key. Rotation issues a new key and revokes the previous one.

## First installation

A native installation creates a random 32-byte master key in `~/.config/tokreef/keys/v1.key` for the service account when both the database and the key directory are new and version 1 is selected. Set `TOKREEF_KEY_DIR` to a private absolute path to override this. Keep environments separate. On Unix use mode 0700 for the directory and 0600 for each key, owned by the service account. Symlinks are rejected. Never print the files or include them in the repository.

Compose mounts `./master-keys` read-only at `/run/secrets/tokreef`. Follow the [first-start instructions](../README.md#docker-compose) before starting the service. Preserve file bytes, names, permissions and versions when switching deployment methods.

## Recovery

Keep separate protected backups of the key directory, configuration and a consistent SQLite snapshot. Stop all writers. Restore into an isolated environment using the matching key versions. Run `doctor` and check accounts, revocations, roles and balances before restoring traffic. Older backups can restore revoked access. Follow the [offline upgrade procedure](../README.md#upgrade-the-database) for supported schema updates.

Startup checks active records against the keys. If a required version is missing or none of its active records can be decrypted, startup fails. Use `doctor` to identify individual damaged records. Restore lost keys from a separate backup. Without the matching material, encrypted values cannot be recovered. Arrange controlled reissuance for affected accounts.

## Rotate the master key

Stop writers and verify the service account, key directory and target database. Back up the originals first. For example, to move from version 1 to 2, initialize the new key in the existing directory.

```sh
export TOKREEF_KEY_DIR=/secure/tokreef/keys
export TOKREEF_KEY_VERSION=2
./tokreef init-master-key
```

Back up the new key separately before continuing. Keep both versions readable.

```sh
./tokreef --config /staging/config.toml rewrap-employee-keys
./tokreef --config /staging/config.toml doctor
```

Rewrapping changes only active envelopes. If any cannot be opened the operation aborts. Employee keys and digests remain unchanged. Set the service's `TOKREEF_KEY_VERSION` to 2 and restart. Retain old versions while any records or retained backups need them. Revoke or rotate a compromised employee key separately.

## Access and delivery

| Operation | Behavior |
| --- | --- |
| Proxy and employee sign-in | Verify the digest, key state and employee status on every authentication. In-flight calls may finish and be billed. Use a protected personal usage request to verify revocation. The public model list requires no key. |
| Employee details | Return auth_version without the plaintext. Auditors cannot see key prefixes. |
| Creation | A super administrator confirms with a password to receive the issued key. Other administrators receive profile data only. |
| Rotate, revoke, disable or enable | Submit auth_version and password, including a JSON body for disable via DELETE. Refresh on a version conflict before deciding whether to retry. |
| POST /user/v1/me/api-key/reveal | The owner must verify the current key or have a trusted SSO authentication within 300 seconds. The console hides the value after 60 seconds. |
| GET /admin/v1/users/import/:batch_id/result | The result file leaves the key column blank. |
| POST /admin/v1/users/import/:batch_id/keys | For 24 hours the original importing super administrator can reconfirm their password to download still-active original issues. Replacements are excluded. |
| POST /sso/exchange | A trusted backend must supply the employee credential and X-TokReef-Service-Token. Set TOKREEF_SSO_CALLER_SHA256 to the lowercase SHA-256 hex digest of a separate high-entropy token. Missing service authentication fails closed. |

Web SSO returns a session. A trusted identity provider may return an integer `auth_time` in Unix seconds for actual reauthentication. Silent refresh and ordinary identity headers do not prove recent authentication. Strip client identity headers at trusted proxies. Never place service tokens in browser code. Use HTTPS for delivery. Signing in again does not reissue missing keys.

## Key protection

The synchronous KeyProtector interface in src/application/credentials.rs supports versioned envelopes. The local adapter in src/infrastructure/keyfile.rs uses ring AES-256-GCM, a fresh nonce and authenticated context including purpose, format, employee, record and version. Proxy authentication uses the SHA-256 digest of a random key without decrypting it. SQLite stores ciphertext, a digest and metadata.

No remote KMS is included. A future adapter should prepare material outside SQLite write transactions or use local envelope encryption. Test outages, timeouts, rotation and audit behavior separately.
