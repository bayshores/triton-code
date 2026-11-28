#!/bin/sh
# Every check a change must pass. The build servers run this same file.
set -eu
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
