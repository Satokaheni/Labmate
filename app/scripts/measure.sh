#!/bin/bash
# Measures one built Labmate.app: three gate runs (history=30), one with history=100 for information,
# and five launches for the launch time. Each run is a fresh process with its own temp store and
# config, opened with `open --env`, and the meter writes its numbers to a temp file.
#
# Usage: app/scripts/measure.sh <path/to/Labmate.app> [--busy] [--dry-run]
#   --busy     run even when the Mac's load is above 8; every line then says busy=1
#   --dry-run  print the plan and the exact commands; start nothing and touch no file
#
# The owner's data is checked, not trusted: a listing of ~/.labmate and of the app's settings
# folder is taken before and after, and the app's settings.json is moved aside for the runs and
# put back after (checked by hash), as decided in dispatch-10 (decision 1). Only the app this script
# starts is quit.
set -u
LOAD_LIMIT=8
RUN_TIMEOUT_S=300
RUNS_GATE=3
RUN_HISTORY_INFO=100

HERE="$(cd "$(dirname "$0")" && pwd)"
APP_DIR="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$APP_DIR/.." && pwd)"
CONFIG_SRC="$REPO/harness/config"
SETTINGS_DIR="$HOME/Library/Application Support/dev.labmate.app"
SETTINGS="$SETTINGS_DIR/settings.json"

BUNDLE=""
BUSY=0
DRY=0
for arg in "$@"; do
  case "$arg" in
    --busy) BUSY=1 ;;
    --dry-run) DRY=1 ;;
    -*) echo "unknown option: $arg" >&2; exit 2 ;;
    *) BUNDLE="$arg" ;;
  esac
done
[ -n "$BUNDLE" ] || { echo "usage: $0 <path/to/Labmate.app> [--busy] [--dry-run]" >&2; exit 2; }
BUNDLE="${BUNDLE%/}"
BIN="$BUNDLE/Contents/MacOS/labmate-app"

load1() { uptime | sed -E 's/.*averages?: //' | awk '{print $1}'; }
too_busy() { awk -v l="$1" 'BEGIN { exit !(l > '"$LOAD_LIMIT"') }'; }
# A listing of a folder, sorted, with name, size and mtime: enough to see any change to its files.
listing() {
  if [ -e "$1" ]; then
    find "$1" -exec stat -f '%N|%z|%m' {} + 2>/dev/null | sort
  else
    echo "absent: $1"
  fi
}

if [ "$DRY" = 0 ]; then
  [ -x "$BIN" ] || { echo "no built app at $BUNDLE (expected $BIN). Build it: npm run tauri build -- --bundles app" >&2; exit 1; }
fi
[ -d "$CONFIG_SRC" ] || { echo "missing harness config at $CONFIG_SRC" >&2; exit 1; }

LOAD_NOW="$(load1)"
echo "Mac load now: $LOAD_NOW (limit $LOAD_LIMIT). Top processes:"
ps -Arco pid,pcpu,comm | head -6
if too_busy "$LOAD_NOW"; then
  if [ "$BUSY" = 0 ]; then
    if [ "$DRY" = 1 ]; then
      echo "a real run would refuse: load $LOAD_NOW is above $LOAD_LIMIT. Quiet the Mac, or pass --busy."
    else
      echo "refusing to run: load $LOAD_NOW is above $LOAD_LIMIT. Quiet the Mac, or pass --busy (every line will say busy=1)." >&2
      exit 1
    fi
  else
    echo "WARNING: load $LOAD_NOW is above $LOAD_LIMIT; --busy given, so every line says busy=1"
  fi
fi
BUSY_TAG="busy=$BUSY"

TMP=""
if [ "$DRY" = 1 ]; then
  echo
  echo "DRY RUN: nothing is started or moved. The steps for $BUNDLE:"
  echo "  1. list ~/.labmate and $SETTINGS_DIR"
  echo "  2. move $SETTINGS aside (if present) to a temp folder"
  echo "  3. a temp config (copy of $CONFIG_SRC) and temp store"
  echo "  4. per run: open -n --env LABMATE_REPLAY=<spec>&meter=1 --env LABMATE_CONFIG=<temp> --env LABMATE_STORE=<temp> --env LABMATE_METER_OUT=<temp file> $BUNDLE"
  echo "     gate x$RUNS_GATE: stream&rate=100&history=30 ; info x1: stream&rate=100&history=$RUN_HISTORY_INFO ; launch x5: stream&rate=100&history=30"
  echo "  5. quit each app it started, put settings.json back, compare the listings"
  exit 0
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/labmate-meter.XXXXXX")"
mkdir -p "$TMP/store" "$TMP/out"
cp -R "$CONFIG_SRC" "$TMP/config"
STARTED=()
MOVED=0
OWNER_SETTINGS="$TMP/owner-settings.json"

restore() {
  local p
  for p in "${STARTED[@]:-}"; do
    [ -n "$p" ] && kill -0 "$p" 2>/dev/null && kill -TERM "$p" 2>/dev/null
  done
  if [ "$MOVED" = 1 ]; then
    # The app may have written its own settings.json during the runs: keep that copy in the temp folder.
    if [ -e "$SETTINGS" ]; then mv "$SETTINGS" "$TMP/app-written-settings.json"; fi
    mv "$OWNER_SETTINGS" "$SETTINGS"
    if [ "$(shasum -a 256 "$SETTINGS" | awk '{print $1}')" = "$OWNER_HASH" ]; then
      echo "settings.json put back; hash matches"
    else
      echo "settings.json put back, but its hash does NOT match. Your copy is kept at $TMP" >&2
      return 1
    fi
  fi
  return 0
}

cleanup() {
  restore || { echo "owner settings NOT restored; temp folder kept: $TMP" >&2; exit 1; }
  listing "$HOME/.labmate" > "$TMP/owner-after-labmate.txt"
  listing "$SETTINGS_DIR" > "$TMP/owner-after-settings.txt"
  if cmp -s "$TMP/owner-before-labmate.txt" "$TMP/owner-after-labmate.txt" && cmp -s "$TMP/owner-before-settings.txt" "$TMP/owner-after-settings.txt"; then
    echo "owner data: ~/.labmate and the app's settings folder unchanged"
  else
    echo "owner data CHANGED; diff of the listings:" >&2
    diff "$TMP/owner-before-labmate.txt" "$TMP/owner-after-labmate.txt" >&2
    diff "$TMP/owner-before-settings.txt" "$TMP/owner-after-settings.txt" >&2
    echo "temp folder kept: $TMP" >&2
    exit 1
  fi
  rm -rf "$TMP"
  echo "temp folders removed"
}
trap cleanup EXIT
trap 'exit 130' INT TERM

listing "$HOME/.labmate" > "$TMP/owner-before-labmate.txt"
listing "$SETTINGS_DIR" > "$TMP/owner-before-settings.txt"
OWNER_HASH=""
if [ -e "$SETTINGS" ]; then
  OWNER_HASH="$(shasum -a 256 "$SETTINGS" | awk '{print $1}')"
  mv "$SETTINGS" "$OWNER_SETTINGS"
  MOVED=1
  echo "settings.json moved aside for the runs"
fi

# The app's pid, from the processes started since `before`. Only that pid is ever quit.
new_pid() {
  local before="$1" p
  for p in $(pgrep -f "$BIN" 2>/dev/null); do
    case " $before " in *" $p "*) ;; *) echo "$p"; return ;; esac
  done
}

one_run() {
  local label="$1" spec="$2" out="$TMP/out/$label.json" before pid i load_before load_after verdict env_ok
  before="$(pgrep -f "$BIN" 2>/dev/null | tr '\n' ' ')"
  load_before="$(load1)"
  open -n \
    --env "LABMATE_REPLAY=$spec&meter=1" \
    --env "LABMATE_CONFIG=$TMP/config" \
    --env "LABMATE_STORE=$TMP/store/$label.db" \
    --env "LABMATE_METER_OUT=$out" \
    "$BUNDLE" || { echo "run=$label open failed" >&2; return 1; }
  pid=""
  for i in $(seq 1 60); do
    pid="$(new_pid "$before")"
    [ -n "$pid" ] && break
    sleep 0.5
  done
  [ -n "$pid" ] || { echo "run=$label: the app did not start" >&2; return 1; }
  STARTED+=("$pid")
  env_ok="$(ps -Eww -o command= -p "$pid" | tr ' ' '\n' | grep -c '^TERM=' || true)"
  for i in $(seq 1 $((RUN_TIMEOUT_S * 2))); do
    [ -s "$out" ] && break
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  if [ ! -s "$out" ]; then
    echo "run=$label: no measurement written (see the app's log)" >&2
  fi
  kill -TERM "$pid" 2>/dev/null
  for i in $(seq 1 30); do kill -0 "$pid" 2>/dev/null || break; sleep 0.5; done
  load_after="$(load1)"
  if [ -s "$out" ]; then
    verdict="$(node --experimental-strip-types "$HERE/meter-verdict.mjs" "$out" 2>>"$TMP/verdict-err.log")"
  else
    verdict="pass=FAIL reason=\"no measurement\""
  fi
  echo "run=$label load_before=$load_before load_after=$load_after $BUSY_TAG term_in_env=$env_ok $verdict"
}

echo
echo "Keep the Labmate window frontmost and focused for each gate run: the view records whether it was."
for i in $(seq 1 $RUNS_GATE); do
  one_run "gate-h30-$i" "stream&rate=100&history=30" || true
done
one_run "info-h$RUN_HISTORY_INFO" "stream&rate=100&history=$RUN_HISTORY_INFO" || true
for i in 1 2 3 4 5; do
  one_run "launch-$i" "stream&rate=100&history=30" || true
done
