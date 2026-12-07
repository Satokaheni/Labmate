#!/usr/bin/env bash
# Mac side: SearXNG for the bench's web_search goals. It runs here, on the home IP, bound to
# 127.0.0.1:8888; the pod serves only the model.
# Usage: searxng.sh install|start|stop|status
#   install  clone the commit in searxng.lock, build a venv, write settings.yml (downloads code)
#   start    run it in the background (pid file and log next to the source)
#   stop     kill it by pid
#   status   run the bench canary against it; prints "ok" or the error
# Everything lives under $LABMATE_BENCH_DIR/searxng, which is never committed or uploaded.
# LABMATE_PYTHON picks the bench's Python (default python3); SEARXNG_URL overrides the address
# the canary queries.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
REPO_URL=https://github.com/searxng/searxng
PORT=8888
URL=${SEARXNG_URL:-http://127.0.0.1:$PORT}
PY=${LABMATE_PYTHON:-python3}

if [ -z "${LABMATE_BENCH_DIR:-}" ]; then
  echo "LABMATE_BENCH_DIR is not set; it names the folder SearXNG is installed under" >&2
  exit 2
fi
D=$LABMATE_BENCH_DIR/searxng
SRC=$D/searxng-src
VENV=$D/searx-pyenv
SETTINGS=$D/settings.yml
PIDFILE=$D/searxng.pid
LOG=$D/searxng.log

live_pid() {  # prints the pid in the pid file when that process is alive
  [ -f "$PIDFILE" ] || return 1
  local pid
  pid=$(cat "$PIDFILE")
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && echo "$pid"
}

install() {
  local commit
  commit=$(tr -d '[:space:]' < "$HERE/searxng.lock")
  if [ -z "$commit" ]; then
    echo "searxng.lock is empty" >&2
    exit 2
  fi
  mkdir -p "$D"
  if [ "$(git -C "$SRC" rev-parse HEAD 2>/dev/null || true)" != "$commit" ]; then
    [ -d "$SRC/.git" ] || git init -q "$SRC"
    git -C "$SRC" fetch -q --depth 1 "$REPO_URL" "$commit"
    git -C "$SRC" checkout -q "$commit"
  fi
  [ -d "$VENV" ] || "$PY" -m venv "$VENV"
  "$VENV/bin/pip" install -q -U pip setuptools wheel pyyaml msgspec typing-extensions pybind11
  (cd "$SRC" && "$VENV/bin/pip" install -q --use-pep517 --no-build-isolation -e .)
  if [ ! -f "$SETTINGS" ]; then
    {
      printf 'use_default_settings: true\ngeneral:\n  debug: false\n  instance_name: "labmate-searxng"\nsearch:\n  safe_search: 0\n  autocomplete: "duckduckgo"\n  formats:\n    - html\n    - json\nserver:\n  bind_address: "127.0.0.1"\n  port: %s\n  secret_key: "%s"\n  limiter: false\n  image_proxy: false\n' \
        "$PORT" "$(openssl rand -hex 32)"
      # duckduckgo and google cse are off: in S3 they answered the home IP with CAPTCHAs and
      # "too many requests" (decision 013). Of the engines turned on, bing and brave registered
      # as general web engines.
      cat <<'EOF'
engines:
  - name: duckduckgo
    disabled: true
  - name: google cse
    disabled: true
  - name: brave
    disabled: false
  - name: mojeek
    disabled: false
  - name: startpage
    disabled: false
  - name: bing
    disabled: false
  - name: wikipedia
    disabled: false
EOF
    } > "$SETTINGS"
  fi
  echo "installed SearXNG $commit under $D"
}

start() {
  local pid
  if pid=$(live_pid); then
    echo "SearXNG is already running (pid $pid); not starting a second copy" >&2
    exit 1
  fi
  [ -d "$SRC" ] && [ -x "$VENV/bin/python" ] || {
    echo "SearXNG is not installed under $D; run searxng.sh install" >&2
    exit 1
  }
  cd "$SRC"
  SEARXNG_SETTINGS_PATH="$SETTINGS" nohup "$VENV/bin/python" -m searx.webapp > "$LOG" 2>&1 < /dev/null &
  echo $! > "$PIDFILE"
  echo "SearXNG started (pid $!), log $LOG; check with searxng.sh status"
}

stop() {
  if [ ! -f "$PIDFILE" ]; then
    echo "no pid file at $PIDFILE; SearXNG is not running"
    return 0
  fi
  local pid
  pid=$(cat "$PIDFILE")
  kill "$pid" 2>/dev/null || true
  rm -f "$PIDFILE"
  echo "SearXNG stopped (pid $pid)"
}

status() {
  PYTHONPATH="$BENCH${PYTHONPATH:+:$PYTHONPATH}" "$PY" -c '
import sys
from labbench.search import canary

r = canary(sys.argv[1], attempts=1)
print("ok" if r["ok"] else r["error"])
sys.exit(0 if r["ok"] else 1)
' "$URL"
}

case "${1:-}" in
  install) install ;;
  start) start ;;
  stop) stop ;;
  status) status ;;
  *)
    echo "usage: searxng.sh install|start|stop|status" >&2
    exit 2
    ;;
esac
