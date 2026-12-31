#!/bin/sh
# Opt-in glibc settings for this process only. Preserve operator overrides.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
binary="$root/target/release/tokreef"
if [ ! -x "$binary" ]; then
    binary="$root/tokreef"
fi
if [ ! -x "$binary" ]; then
    echo "Build the console and run cargo build --release --locked first." >&2
    exit 1
fi
case "$(getconf GNU_LIBC_VERSION 2>/dev/null || true)" in
    glibc\ *)
        export MALLOC_ARENA_MAX="${MALLOC_ARENA_MAX:-2}"
        export MALLOC_TRIM_THRESHOLD_="${MALLOC_TRIM_THRESHOLD_:-131072}"
        ;;
esac
exec "$binary" "$@"
