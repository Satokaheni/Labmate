#!/usr/bin/env bash
# Mac side: at an absolute deadline, remove the pod and confirm it is gone. Cleanup of
# the tunnel and local processes always runs, even when removal failed.
# Usage: hard_stop.sh [--dry-run] [--now] <pod-id> <minutes>
set -euo pipefail

# Keep the Mac awake while the timer runs: re-exec once under caffeinate.
DRY_ARG=0
for a in "$@"; do [ "$a" = "--dry-run" ] && DRY_ARG=1; done
if [ "$DRY_ARG" = 0 ] && [ -z "${HARD_STOP_CAFFEINATED:-}" ] && command -v caffeinate >/dev/null 2>&1; then
  export HARD_STOP_CAFFEINATED=1
  exec caffeinate -i bash "${BASH_SOURCE[0]}" "$@"
fi

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}
PKILL_CMD=${HARD_STOP_PKILL:-pkill}

DRY=0
NOW=0
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) DRY=1; shift ;;
    --now) NOW=1; shift ;;
    *) break ;;
  esac
done
POD_ID=${1:?usage: hard_stop.sh [--dry-run] [--now] <pod-id> <minutes>}
MINUTES=${2:?usage: hard_stop.sh [--dry-run] [--now] <pod-id> <minutes>}
if ! [[ "$MINUTES" =~ ^[0-9]+$ ]]; then
  echo "minutes must be a whole number" >&2
  exit 64
fi

log() {
  local line
  line="$(date -u +%H:%M:%SZ) $*"
  echo "$line"
  if [ "$DRY" = 0 ]; then mkdir -p "$STATE"; echo "$line" >> "$STATE/hard_stop.log"; fi
}

if [ "$DRY" = 1 ]; then
  log "dry-run: would wait until the deadline ($MINUTES min from start), in 30 s steps"
  log "dry-run: would run runpodctl remove pod $POD_ID (up to 3 tries), then runpodctl get pod to confirm"
  log "dry-run: would kill tunnel from $STATE/tunnel.pid"
  log "dry-run: would run $PKILL_CMD -f labmate processes"
  exit 0
fi

mkdir -p "$STATE"
DEADLINE=$(( $(date +%s) + MINUTES * 60 ))
log "hard stop armed for pod $POD_ID: $MINUTES min"
if [ "$NOW" = 0 ]; then
  while :; do
    LEFT=$(( DEADLINE - $(date +%s) ))
    if [ "$LEFT" -le 0 ]; then break; fi
    STEP=30
    if [ "$LEFT" -lt "$STEP" ]; then STEP=$LEFT; fi
    sleep "$STEP"
  done
fi

log "deadline reached: removing pod $POD_ID"
for attempt in 1 2 3; do
  RC=0
  OUT=$(runpodctl remove pod "$POD_ID" 2>&1) || RC=$?
  log "remove attempt $attempt rc=$RC: $(printf '%s' "$OUT" | tr '\n' ' ' | cut -c1-300)"
  if [ "$RC" -eq 0 ]; then break; fi
done

GONE=0
if LIST=$(runpodctl get pod 2>&1); then
  if printf '%s\n' "$LIST" | awk -v id="$POD_ID" '$1 == id { found = 1 } END { exit !found }'; then
    log "NOT REMOVED: pod $POD_ID is still listed after 3 attempts"
  else
    log "removed and confirmed gone: pod $POD_ID"
    GONE=1
  fi
else
  log "NOT CONFIRMED: runpodctl get pod failed, so the state of pod $POD_ID is unknown"
fi

# Cleanup always runs, whatever the removal result.
if [ -f "$STATE/tunnel.pid" ]; then
  kill "$(cat "$STATE/tunnel.pid")" 2>/dev/null || true
  log "tunnel stop requested"
fi
# Bracket trick: the pattern must not match this script's own command line.
"$PKILL_CMD" -f '/labmat[e]( |$)' 2>/dev/null || true
log "cleanup done"

if [ "$GONE" = 1 ]; then
  exit 0
fi
log "LOUD: pod $POD_ID may still be running and billing. Remove it by hand: runpodctl remove pod $POD_ID"
exit 1
