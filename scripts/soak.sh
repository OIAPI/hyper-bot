#!/usr/bin/env bash
# 长时间浸泡测试：启动 mock OneBot + N 个 hello 插件，定期记录 RSS/日志/磁盘。
# 用法：scripts/soak.sh [小时] [插件数量]
# 快速测试：SOAK_SECONDS=60 scripts/soak.sh 1 5
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HOURS="${1:-72}"
PLUGINS="${2:-10}"
SECONDS_TOTAL="${SOAK_SECONDS:-$((HOURS * 3600))}"
WORK="$(mktemp -d /tmp/hyper-soak.XXXXXX)"
DATA="$WORK/data"
CSV="$WORK/rss.csv"
LOG="$WORK/soak.log"

cleanup() {
  pkill -f "mock_onebot" 2>/dev/null || true
  if [ -n "${BOT_PID:-}" ]; then kill "$BOT_PID" 2>/dev/null || true; fi
}
trap cleanup EXIT

cd "$ROOT"
echo "==> build release + mock"
cargo build --release --workspace >/dev/null
cargo build --release --example mock_onebot >/dev/null

# /sdcard 这类 noexec 挂载不能直接执行，统一复制到 /tmp。
cp target/release/hyper-bot "$WORK/hyper-bot"
cp target/release/examples/mock_onebot "$WORK/mock_onebot"
cp target/release/libhello_plugin.so "$WORK/libhello_plugin.so"
chmod +x "$WORK/hyper-bot" "$WORK/mock_onebot"

mkdir -p "$DATA"
export HYPER_DATA_DIR="$DATA"
export HYPER_PLUGINS_DIR="$DATA/plugins"
export HYPER_LOG_FILE="$DATA/logs/hyper.jsonl"
export DATABASE_URL="sqlite://$DATA/database.sqlite?mode=rwc"
export HYPER_AUTOSTART=0

"$WORK/hyper-bot" migrate >/dev/null 2>&1

echo "==> seed plugins"
"$WORK/hyper-bot" >/dev/null 2>&1 &
SEED_PID=$!
sleep 2
curl -s http://127.0.0.1:8000/api/plugins >/dev/null || true
kill "$SEED_PID" 2>/dev/null || true
wait "$SEED_PID" 2>/dev/null || true

for i in $(seq 1 "$PLUGINS"); do
  mkdir -p "$DATA/plugins/p$i"
  cp "$WORK/libhello_plugin.so" "$DATA/plugins/p$i/"
  cat > "$DATA/plugins/p$i/plugin.toml" <<EOF
id = "p$i"
name = "P$i"
version = "0.1.0"
kind = "extension"
entry = ["libhello_plugin.so"]
enabled = true
auto_start = true
hooks = ["bot/message"]
EOF
done

cat > "$DATA/plugins/onebot/config.json" <<EOF
{"ws_url":"ws://127.0.0.1:3401","http_url":"http://127.0.0.1:3400","token":""}
EOF
sed -i 's/^enabled = false/enabled = true/; s/^auto_start = false/auto_start = true/' "$DATA/plugins/onebot/plugin.toml"

echo "==> start mock + bot (duration ${SECONDS_TOTAL}s)"
MOCK_HTTP_PORT=3400 MOCK_WS_PORT=3401 MOCK_RATE_MS=50 "$WORK/mock_onebot" >"$WORK/mock.log" 2>&1 &
MOCK_PID=$!

export HYPER_AUTOSTART=1
export HYPER_LOG_LEVEL=info
export HYPER_LOG_MAX_BYTES=10485760
export HYPER_LOG_MAX_FILES=5
"$WORK/hyper-bot" >"$WORK/bot.log" 2>&1 &
BOT_PID=$!

echo "elapsed_s,rss_kb,processes,log_bytes" >"$CSV"
START=$(date +%s)
while true; do
  NOW=$(date +%s)
  ELAPSED=$((NOW - START))
  RSS=$(ps -eo rss,args | grep "$WORK/hyper-bot" | grep -v grep | awk '{s+=$1} END{print s+0}')
  PROCS=$(ps -eo args | grep "$WORK/hyper-bot" | grep -v grep | wc -l)
  LOG_BYTES=$(du -sb "$DATA/logs" 2>/dev/null | awk '{print $1}')
  echo "$ELAPSED,$RSS,$PROCS,${LOG_BYTES:-0}" >>"$CSV"
  echo "[$ELAPSED s] rss=${RSS}KB procs=$PROCS logs=${LOG_BYTES:-0}B"
  if [ "$ELAPSED" -ge "$SECONDS_TOTAL" ]; then break; fi
  sleep 60
done

echo "==> done"
echo "csv: $CSV"
echo "bot log: $WORK/bot.log"
echo "mock log: $WORK/mock.log"
