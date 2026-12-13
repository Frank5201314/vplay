#!/usr/bin/env sh
set -eu
cargo run --release --locked -p junqi-cli -- simulate --games 100000 --seed "${1:-20261107}" --allow-synthetic --assume-provisional > "${2:-nightly-summary.json}"
