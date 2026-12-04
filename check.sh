#!/bin/sh
# Every check a change must pass. The build servers run this same file.
set -eu
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
if command -v node >/dev/null 2>&1; then
  node --check npm/bin/triton-code.js
  node --check npm/pack.mjs
fi
