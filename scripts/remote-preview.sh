#!/bin/sh
# Starts a prebuilt executable by SSH. No local build and no public listener.
set -eu
host=${1:?Pass the SSH alias for the development host}
port=${2:-52784}
case "${3:-desktop}" in
    desktop) mode=--no-browser ;;
    serve) mode=serve ;;
    *) echo 'Use desktop or serve as the third argument' >&2; exit 1 ;;
esac
case "$port" in ''|*[!0-9]*) echo 'Invalid port' >&2; exit 1;; esac
if [ "$port" -lt 1024 ] || [ "$port" -gt 65535 ]; then exit 1; fi
fragment=
if command -v python3 >/dev/null 2>&1; then
    fragment=$(python3 "$(dirname "$0")/preview-version.py" 2>/dev/null || true)
fi
echo "http://127.0.0.1:$port/$fragment"
exec ssh -t -o ExitOnForwardFailure=yes -L "127.0.0.1:$port:127.0.0.1:$port" "$host" \
    "cd ~/sts2-seed && exec ./target/release/spirelens $mode --port $port"
