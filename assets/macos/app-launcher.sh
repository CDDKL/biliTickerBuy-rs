#!/usr/bin/env bash
# Launches the bundled btb-server for the macOS app bundle and opens the Web UI.
set -euo pipefail

# Resolve bundle paths relative to this executable under Contents/MacOS.
SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
RESOURCES_DIR="$(CDPATH= cd -- "$SCRIPT_DIR/../Resources" && pwd)"
SERVER_BIN="$RESOURCES_DIR/btb-server"
WEB_DIST="$RESOURCES_DIR/web"

# Use the same persistent data directory as the CLI install so existing data is kept.
DATA_DIR="${HOME}/.local/share/biliTickerBuy"
LOG_DIR="${HOME}/Library/Logs/biliTickerBuy"
SERVER_LOG="$LOG_DIR/server.log"
LAUNCHER_LOG="$LOG_DIR/launcher.log"
PID_FILE="$LOG_DIR/server.pid"
PORT_FILE="$LOG_DIR/server.port"
LOCK_DIR="$LOG_DIR/launch.lock"

# Preferred starting port; btb-server and this launcher skip busy ports upward.
BASE_PORT="${BTB_APP_PORT:-7860}"
MAX_PORT_PROBES="${BTB_MAX_PORT_PROBES:-100}"
LOCK_HELD=0

# Logs a timestamped launcher message to stderr and the launcher log file.
log() {
  local line
  line="$(date '+%Y-%m-%d %H:%M:%S') [launcher] $*"
  printf '%s\n' "$line" >&2
  printf '%s\n' "$line" >>"$LAUNCHER_LOG" 2>/dev/null || true
}

# Shows a native alert so startup failures are visible when launched from Finder.
show_alert() {
  local message="$1"
  if command -v osascript >/dev/null 2>&1; then
    osascript \
      -e 'on run argv' \
      -e 'display alert (item 1 of argv) message (item 2 of argv) as critical' \
      -e 'end run' \
      "biliTickerBuy" "$message" >/dev/null 2>&1 || true
  fi
}

# Returns success when a biliTickerBuy server answers with its health marker.
is_our_server() {
  local url="$1"
  curl -fsS --max-time 1 "${url}/api/health" 2>/dev/null |
    grep -q '"app"[[:space:]]*:[[:space:]]*"biliTickerBuy"'
}

# Finds an already-running biliTickerBuy server, preferring the saved port.
find_running_url() {
  local saved_url=""
  if [[ -f "$PORT_FILE" ]]; then
    saved_url="$(cat "$PORT_FILE" 2>/dev/null || true)"
    if [[ -n "$saved_url" ]] && is_our_server "$saved_url"; then
      printf '%s\n' "$saved_url"
      return 0
    fi
  fi
  # Probe only the local ports currently in the candidate range instead of all 100+.
  local ports=""
  if command -v lsof >/dev/null 2>&1; then
    ports="$(
      lsof -nP -iTCP -sTCP:LISTEN -Fn 2>/dev/null |
        sed -n 's/^n.*:\([0-9][0-9]*\)$/\1/p' |
        sort -un || true
    )"
  fi
  local port url
  while IFS= read -r port; do
    [[ -z "$port" ]] && continue
    if ((port < BASE_PORT || port > BASE_PORT + MAX_PORT_PROBES)); then
      continue
    fi
    url="http://127.0.0.1:${port}"
    if is_our_server "$url"; then
      printf '%s\n' "$url"
      return 0
    fi
  done <<<"$ports"
  return 1
}

# Prints the resolved Web UI URL and whether this launch started the server.
emit_result() {
  local url="$1"
  local owned="$2"
  printf 'URL=%s\nOWNED=%s\n' "$url" "$owned"
}

# Opens the Web UI in the default browser unless disabled for automated checks.
open_ui() {
  local url="$1"
  if [[ "${BTB_NO_BROWSER:-0}" == "1" ]]; then
    log "BTB_NO_BROWSER=1; skipping browser open for ${url}"
    return 0
  fi
  open "$url"
}

# Acquires a single-launch lock and clears it if the recorded owner is gone.
# Returns 1 if another launcher holds the lock for too long.
acquire_lock() {
  local attempts=0
  local owner=""
  while ! mkdir "$LOCK_DIR" 2>/dev/null; do
    owner="$(cat "$LOCK_DIR/pid" 2>/dev/null || true)"
    if [[ -n "$owner" ]] && ! kill -0 "$owner" 2>/dev/null; then
      rm -rf "$LOCK_DIR"
      continue
    fi
    attempts=$((attempts + 1))
    if ((attempts >= 75)); then
      return 1
    fi
    sleep 0.2
  done
  printf '%s\n' "$$" >"$LOCK_DIR/pid"
  LOCK_HELD=1
}

# Releases the launch lock if this launcher acquired it.
release_lock() {
  if [[ "$LOCK_HELD" == "1" ]]; then
    rm -rf "$LOCK_DIR"
  fi
}

mkdir -p "$LOG_DIR" "$DATA_DIR"
touch "$SERVER_LOG" "$LAUNCHER_LOG"
trap release_lock EXIT

# Refuse to run with an incomplete bundle instead of starting a broken server.
if [[ ! -x "$SERVER_BIN" || ! -d "$WEB_DIST" ]]; then
  log "missing bundle resources under $RESOURCES_DIR"
  show_alert "应用资源不完整，请重新打包 biliTickerBuy.app。"
  exit 1
fi

# Repeated launches reuse the existing app server and just open the browser.
if EXISTING_URL="$(find_running_url)"; then
  log "btb-server already responding on ${EXISTING_URL}; opening browser"
  emit_result "$EXISTING_URL" 0
  open_ui "$EXISTING_URL"
  exit 0
fi

# Serialize concurrent launches so two servers are never started for one app.
if ! acquire_lock; then
  log "launch lock still held; checking whether another launch finished starting the server"
  if EXISTING_URL="$(find_running_url)"; then
    emit_result "$EXISTING_URL" 0
    open_ui "$EXISTING_URL"
    exit 0
  fi
  log "timed out waiting for another launch; see ${LAUNCHER_LOG}"
  show_alert "另一个启动流程尚未完成，请稍后重试或查看日志：${LAUNCHER_LOG}"
  exit 1
fi

# A previous lock holder may have started the server while this launch waited.
if EXISTING_URL="$(find_running_url)"; then
  log "btb-server started by another launch on ${EXISTING_URL}; opening browser"
  emit_result "$EXISTING_URL" 0
  open_ui "$EXISTING_URL"
  exit 0
fi

# Record the log offset so the actual port can be read from the fresh startup line.
START_LINE="$(wc -l <"$SERVER_LOG" | tr -d ' ')"
START_LINE="${START_LINE:-0}"

# Start the server detached; it skips busy ports upward from BASE_PORT.
log "starting btb-server from port ${BASE_PORT} with data dir ${DATA_DIR}"
cd "$DATA_DIR"
nohup env \
  BTB_BIND="127.0.0.1:${BASE_PORT}" \
  BTB_DATA_DIR="$DATA_DIR" \
  BTB_WEB_DIST="$WEB_DIST" \
  "$SERVER_BIN" >>"$SERVER_LOG" 2>&1 </dev/null &
SERVER_PID=$!
printf '%s\n' "$SERVER_PID" >"$PID_FILE"

# Wait for the new server to announce its actual listening URL, then confirm health.
READY=0
ACTUAL_URL=""
for ((i = 0; i < 120; i++)); do
  ACTUAL_URL="$(
    tail -n +$((START_LINE + 1)) "$SERVER_LOG" 2>/dev/null |
      grep -o 'btb-server listening on http://[^[:space:]]*' |
      tail -n 1 |
      sed 's/^btb-server listening on //' || true
  )"
  if [[ -n "$ACTUAL_URL" ]] && is_our_server "$ACTUAL_URL"; then
    READY=1
    break
  fi
  if ! kill -0 "$SERVER_PID" 2>/dev/null; then
    break
  fi
  sleep 0.25
done

# Surface startup errors instead of leaving a silent failed double-click.
if [[ "$READY" != "1" || -z "$ACTUAL_URL" ]]; then
  log "btb-server failed to start from port ${BASE_PORT}; see ${SERVER_LOG}"
  show_alert "无法在 ${BASE_PORT} 及后续空闲端口启动 biliTickerBuy 服务，请查看日志：${SERVER_LOG}"
  exit 1
fi

printf '%s\n' "$ACTUAL_URL" >"$PORT_FILE"
log "btb-server ready on ${ACTUAL_URL} (pid ${SERVER_PID}); opening browser"
emit_result "$ACTUAL_URL" 1
open_ui "$ACTUAL_URL"
