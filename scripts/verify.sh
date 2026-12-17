#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked --no-fail-fast
cargo build --release --locked
python3 scripts/smoke.py target/release/spirelens
