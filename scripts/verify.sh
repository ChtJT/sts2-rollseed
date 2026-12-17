#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked --no-fail-fast
cargo build --release --locked
python3 scripts/smoke.py target/release/spirelens
python3 scripts/check-service.py target/release/spirelens --proxy
if command -v node >/dev/null 2>&1; then
    node --check web/app.js
    node --check web/search.js
    node tests/search.cjs
    node tests/matches.cjs
    node tests/history.cjs
fi
