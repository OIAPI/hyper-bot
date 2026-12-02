#!/usr/bin/env bash
# 最小 JSON-RPC 插件宿主示例：每行一个 JSON。
while IFS= read -r line; do
  case "$line" in
    *'"initialize"'*)
      printf '%s
' '{"jsonrpc":"2.0","id":1,"result":{"ok":true}}'
      printf '%s
' '{"jsonrpc":"2.0","method":"log","params":{"level":"info","message":"echo plugin ready"}}'
      ;;
    *'"event"'*)
      printf '%s
' '{"jsonrpc":"2.0","method":"log","params":{"level":"info","message":"echo plugin got event"}}'
      ;;
    *'"shutdown"'*) exit 0 ;;
  esac
done
