#!/usr/bin/env bash
# Run on a disposable Compose project. Never use a developer's data directory.
set -euo pipefail
image=${1:-$(docker compose config --images)}
dir=$(mktemp -d)
cp docker-compose.yml "$dir/"
cd "$dir"
export TOKREEF_UID TOKREEF_GID
TOKREEF_UID=$(id -u)
TOKREEF_GID=$(id -g)
mkdir -m 700 docker-data master-keys
project="tokreef-check-$$"
compose() { docker compose -p "$project" -f docker-compose.yml -f smoke.yml "$@"; }
cleanup() {
  compose down --volumes --timeout 60
  rm -rf -- "$dir"
}
cat > smoke.yml <<YAML
services:
  tokreef:
    image: $image
    restart: "no"
    ports: !override
      - "127.0.0.1::8080"
      - "127.0.0.1::8081"
YAML
trap cleanup EXIT
docker run --rm --pull=never --network none --user "$TOKREEF_UID:$TOKREEF_GID" -e TOKREEF_KEY_DIR=/keys \
  -v "$dir/master-keys:/keys" "$image" /app/tokreef init-master-key
for phase in first restart; do
  compose up -d --no-build --pull never
  for port in 8080 8081; do
    address=$(compose port tokreef "$port")
    # A port forward can reset early connections before the guest starts listening.
    for attempt in {1..11}; do
      if curl --noproxy '*' -fsS --max-time 5 "http://$address/health" | grep -qx OK; then
        break
      fi
      if (( attempt == 11 )); then
        echo "Gateway health check failed on port $port" >&2
        exit 1
      fi
      sleep 1
    done
  done
  test -s docker-data/config.toml
  test -s docker-data/tokreef.db
  compose stop
  echo "$phase health checks passed"
done
compose run --rm --no-deps --pull never tokreef /app/tokreef doctor
