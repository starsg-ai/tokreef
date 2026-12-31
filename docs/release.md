# Release checks

[简体中文](release.zh-CN.md) · [Contributing](../CONTRIBUTING.md)

## Prepare a candidate

1. Review the commit author, committer and sign-off before staging. Use a repository-local identity you are authorized to publish. Review the exact staged paths, especially configuration, logs, screenshots and test output. Never import private repository history into a public release.
2. Match the Cargo and npm package versions, both lockfiles, image label, Compose tag, Kubernetes example, READMEs and changelog. Keep the candidate marked unreleased until publication. The web console reads its version from web/package.json.
3. Check dependency changes against the bundled license collections. Review the actual license texts and notices in addition to the automated package inventory check. Do not reuse an older SBOM. Preserve released migration files and add new migrations sequentially.
4. Run the checks below from the root of a clean checkout using Python 3.11+, Node.js 22, Rust 1.97 and Docker Compose 2.24.4 or later. Use an isolated environment with no live provider credentials.

~~~sh
python3 scripts/check-release.py
(cd web && npm ci --ignore-scripts --no-audit --no-fund && npm run build)
cargo build --locked
cargo test --locked -- --test-threads=4
(cd web && npx --no-install playwright install chromium && npm run e2e)
docker compose config --quiet
docker compose build
bash scripts/smoke-image.sh
~~~

The smoke test creates temporary data and key directories, uses random loopback ports and runs doctor after a restart. Run it as a non-root user on a local Docker engine. The smoke test uses the Compose !override tag. The gateway itself does not need this override.

Build the x86_64 Linux archive with the GNU target. Test on the oldest supported glibc environment, preserve execute permission on scripts/run-native.sh and verify both direct and launcher startup. Record the library version and allocator settings with benchmarks.

## Automation

The [CI workflow](../.github/workflows/ci.yml) runs on pull requests, main branch pushes and manual dispatch. It requests read-only repository contents. Manual dispatch also prepares a Linux AMD64 image archive with SHA-256 checksums and retains the review artifact for seven days. The workflow creates no tag, public release or registry push.

## Before publishing

- Validate the final Linux AMD64 and ARM64 images, startup, graceful shutdown, key recovery, migrations and interrupted-call reconciliation on disposable data.
- Refresh dependency and container security reports and generate the SBOM from the actual candidate. Verify distribution checksums and include LICENSE, NOTICE, THIRD_PARTY_NOTICES.md, TRADEMARKS.md and licenses/.
- Use approved accounts and synthetic input for live provider checks. Record which protocols were exercised. Measure latency and error rates under a documented load before publishing throughput claims.
- Review both language editions, links, screenshots, security contact and release notes. Confirm the supported upgrade path, backup instructions and limitations. Publication is a separate maintainer decision.
