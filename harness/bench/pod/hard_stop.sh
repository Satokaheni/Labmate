#!/usr/bin/env bash
# Mac side: after <minutes>, remove the pod, then stop the tunnel and local labmate processes.
# Usage: hard_stop.sh [--dry-run] <pod-id> <minutes>
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}

DRY=0
if [ "${1:-}" = "--dry-run" ]; then DRY=1; shift; fi
POD_ID=${1:?usage: hard_stop.sh [--dry-run] <pod-id> <minutes>}
MINUTES=${2:?usage: hard_stop.sh [--dry-run] <pod-id> <minutes>}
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
  log "dry-run: would sleep $MINUTES min"
  log "dry-run: would run runpodctl remove pod $POD_ID"
  log "dry-run: would kill tunnel from $STATE/tunnel.pid"
  log "dry-run: would pkill labmate processes"
  exit 0
fi

log "hard stop for pod $POD_ID in $MINUTES min"
sleep $((MINUTES * 60))
log "hard stop: remove pod $POD_ID"
runpodctl remove pod "$POD_ID" 2>&1 | grep -v deprecated || true
if [ -f "$STATE/tunnel.pid" ]; then
  kill "$(cat "$STATE/tunnel.pid")" 2>/dev/null || true
  log "hard stop: tunnel stopped"
fi
# Bracket trick: the pattern must not match this script's own command line.
pkill -f '/labmat[e]( |$)' 2>/dev/null || true
log "hard stop: done"
