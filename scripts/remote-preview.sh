#!/bin/sh
# Starts a prebuilt executable by SSH. No local build and no public listener.
set -eu
host=${1:?Pass the SSH alias for the development host}
case "$host" in -*) echo 'Invalid SSH host' >&2; exit 1;; esac
port=${2:-52784}
case "${3:-desktop}" in
    desktop) mode=--no-browser ;;
    serve) mode=serve ;;
    *) echo 'Use desktop or serve as the third argument' >&2; exit 1 ;;
esac
case "$port" in ''|*[!0-9]*) echo 'Invalid port' >&2; exit 1;; esac
if [ "$port" -lt 1024 ] || [ "$port" -gt 65535 ]; then exit 1; fi
# The remote shell starts in the account's home directory. Use a quoted
# literal in the command, including for absolute paths or names with spaces.
directory=${4:-${SPIRELENS_REMOTE_DIR:-sts2-seed}}
case "$directory" in
    *"'"*|*[[:cntrl:]]*) echo 'Invalid remote directory' >&2; exit 1 ;;
    /*) ;;
    *) directory=./$directory ;;
esac
fragment=
if command -v python3 >/dev/null 2>&1; then
    fragment=$(python3 "$(dirname "$0")/preview-version.py" 2>/dev/null || true)
fi
echo "http://127.0.0.1:$port/$fragment"
exec ssh -t -o ExitOnForwardFailure=yes -L "127.0.0.1:$port:127.0.0.1:$port" "$host" \
    "cd '$directory' && exec ./target/release/spirelens $mode --port $port"
