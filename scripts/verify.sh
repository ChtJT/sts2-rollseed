#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked --no-fail-fast
cargo build --release --locked
python3 scripts/smoke.py target/release/spirelens
python3 scripts/check-mcp.py target/release/spirelens
python3 scripts/check-service.py target/release/spirelens --proxy
python3 scripts/check-cache.py target/release/spirelens
if command -v node >/dev/null 2>&1; then
    node --check web/app.js
    node --check web/effects.js
    node --check web/spec.js
    node --check web/drill.js
    node --check web/path.js
    node --check web/map.js
    node --check web/editor.js
    node --check web/search.js
    node --check web/route.js
    node tests/route.cjs
    node tests/search.cjs
    node tests/task.cjs
    node tests/spec.cjs
    node tests/phase-b.cjs
    node tests/phase-c.cjs
    node tests/matches.cjs
    node tests/history.cjs
fi
