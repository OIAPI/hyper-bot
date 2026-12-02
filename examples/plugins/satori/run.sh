#!/usr/bin/env bash
# 定位二进制：优先 HYPER_BIN_DIR，其次仓库 target/debug（开发期）。
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
BIN_DIR="${HYPER_BIN_DIR:-$ROOT/target/debug}"
exec "$BIN_DIR/satori-plugin" "$@"
