#!/usr/bin/env bash
# Mac side: at an absolute deadline, remove the pod and confirm it is gone, retrying with
# backoff for up to 30 minutes. If it is still not gone, log loudly and fire a macOS
# notification. Cleanup of the tunnel and local processes always runs, even when removal failed.
# Usage: hard_stop.sh [--dry-run] [--now] <pod-id> <minutes>
#
# This script runs the timer itself. caffeinate only keeps the Mac awake in the
# background; its failure can never stop the timer. Logging and the state dir are
# best-effort: once armed, nothing may abort the path to the remove, confirm, cleanup.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}
PKILL_CMD=${HARD_STOP_PKILL:-pkill}
CALL_TIMEOUT=${RUNPODCTL_CALL_TIMEOUT:-60}
if ! [[ "$CALL_TIMEOUT" =~ ^[1-9][0-9]*$ ]]; then CALL_TIMEOUT=60; fi

# runpodctl with a time limit in seconds ($1), so a hung call can never stall the cap check,
# the cleanup or the notification. A watchdog forks the command and, on timeout,
# sends TERM, waits up to 2 s for it to exit, then KILL, and exits 124. alarm+exec is not enough:
# a Go binary such as runpodctl ignores SIGALRM. A timed-out call fails like any other failure.
rpc_with() {  # $1 seconds, rest: runpodctl arguments
  local limit=$1
  shift
  if command -v perl >/dev/null 2>&1; then
    perl -MPOSIX=:sys_wait_h -e '
      my $t = shift;
      my $pid = fork;
      defined $pid or exit 125;
      if (!$pid) { exec @ARGV; exit 127 }
      $SIG{ALRM} = sub {
        kill "TERM", $pid;
        my $done = 0;
        for (1 .. 20) {
          if (waitpid($pid, WNOHANG) == $pid) { $done = 1; last }
          select(undef, undef, undef, 0.1);
        }
        unless ($done) { kill "KILL", $pid; waitpid($pid, 0) }
        exit 124;
      };
      alarm $t;
      waitpid($pid, 0);
      alarm 0;
      exit(($? & 127) ? 128 + ($? & 127) : $? >> 8);
    ' "$limit" runpodctl "$@"
  else
    runpodctl "$@"
  fi
}

rpc() { rpc_with "$CALL_TIMEOUT" "$@"; }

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
  echo "$line" 2>/dev/null || true
  if [ "$DRY" = 0 ]; then
    mkdir -p "$STATE" 2>/dev/null || true
    echo "$line" >> "$STATE/hard_stop.log" 2>/dev/null || true
  fi
}

if [ "$DRY" = 1 ]; then
  log "dry-run: would wait until the deadline ($MINUTES min from start), in 30 s steps"
  log "dry-run: would run runpodctl remove pod $POD_ID with backoff (30 s, 60 s, 120 s, then every 120 s, for at most 30 min) until runpodctl get pod confirms it is gone"
  log "dry-run: would kill tunnel from $STATE/tunnel.pid"
  log "dry-run: would run $PKILL_CMD -f labmate processes"
  exit 0
fi

# Keep the Mac awake while this process lives. Background and ignored: a failing or
# missing caffeinate must never stop the timer.
if command -v caffeinate >/dev/null 2>&1; then
  caffeinate -i -w $$ >/dev/null 2>&1 </dev/null &
fi

mkdir -p "$STATE" 2>/dev/null || true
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

# From here on nothing may abort the script. Every step below checks its own status,
# so errors are handled explicitly instead of by set -e.
set +e

log "deadline reached: removing pod $POD_ID"
# Retry with backoff until the pod is confirmed gone, for at most CAP seconds. Every round is
# remove, then list: a remove that "worked" but left the pod listed is retried too, and a
# remove that errored but left no pod counts as gone. Only a trusted listing (exit 0 in time, with
# an ID header line) can confirm that; anything else is NOT CONFIRMED and retried. Overrides exist
# for tests.
BACKOFFS=(${HARD_STOP_BACKOFFS:-30 60 120})
REPEAT_S=${HARD_STOP_REPEAT_S:-120}
CAP_S=${HARD_STOP_CAP_S:-1800}
STARTED=$(date +%s)
GONE=0
attempt=0
while :; do
  attempt=$((attempt + 1))
  RC=0
  OUT=$(rpc remove pod "$POD_ID" 2>&1) || RC=$?
  log "remove attempt $attempt rc=$RC: $(printf '%s' "$OUT" | tr '\n' ' ' | cut -c1-300)"
  if LIST=$(rpc get pod 2>/dev/null) && printf '%s\n' "$LIST" | awk '$1 == "ID" { ok = 1 } END { exit !ok }'; then
    if printf '%s\n' "$LIST" | awk -v id="$POD_ID" '$1 == id { found = 1 } END { exit !found }'; then
      log "pod $POD_ID is still listed after attempt $attempt"
    else
      log "removed and confirmed gone: pod $POD_ID"
      GONE=1
      break
    fi
  else
    log "NOT CONFIRMED: runpodctl get pod failed or gave no ID header, so the state of pod $POD_ID is unknown"
  fi
  ELAPSED=$(( $(date +%s) - STARTED ))
  if [ "$ELAPSED" -ge "$CAP_S" ]; then
    log "NOT REMOVED: pod $POD_ID still not confirmed gone after $attempt attempts / ${ELAPSED}s"
    break
  fi
  if [ "$attempt" -le "${#BACKOFFS[@]}" ]; then
    WAIT=${BACKOFFS[$((attempt - 1))]}
  else
    WAIT=$REPEAT_S
  fi
  log "retrying removal in ${WAIT}s"
  sleep "$WAIT"
done

# Cleanup always runs, whatever the removal result.
if [ -f "$STATE/tunnel.pid" ]; then
  kill "$(cat "$STATE/tunnel.pid" 2>/dev/null)" 2>/dev/null
  log "tunnel stop requested"
fi
# Bracket trick: the pattern must not match this script's own command line.
"$PKILL_CMD" -f '/labmat[e]( |$)' 2>/dev/null
log "cleanup done"

if [ "$GONE" = 1 ]; then
  exit 0
fi
log "LOUD: pod $POD_ID may still be running and billing. Remove it by hand: runpodctl remove pod $POD_ID"
# A macOS notification, so the owner sees it without reading a log. Failure (no osascript,
# no GUI session) is ignored.
if command -v osascript >/dev/null 2>&1; then
  osascript -e "display notification \"Pod $POD_ID may still be billing. Run: runpodctl remove pod $POD_ID\" with title \"Labmate hard stop FAILED\"" >/dev/null 2>&1
fi
exit 1
