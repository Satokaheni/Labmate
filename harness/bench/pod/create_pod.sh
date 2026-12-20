#!/usr/bin/env bash
# Mac side: rent the benchmark GPU pod, then arm the hard stop. Tries each GPU once.
# Usage: create_pod.sh [--dry-run] <hours>
#
# The hard stop runs on this Mac, in its own session, and is checked after arming. For a
# second line of defence on the pod itself, run setup.sh there with
# BACKSTOP_MINUTES=<hours*60+15>; this script prints the number. That backstop deletes the
# pod (a stopped pod still bills for disk).
#
# Billing safety: refuse if a pod is already recorded or listed. Bound every create
# with a timeout. After any create that yields no id, list pods again before trying
# anything else, and adopt a labmate-bench pod that appeared. Every runpodctl call is bounded
# by RUNPODCTL_CALL_TIMEOUT (default 60 s). A pod listing counts only when it exited 0 in time
# and has an ID header line; an untrusted listing never proves a pod is gone.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}
HARD_STOP_BIN=${HARD_STOP_BIN:-$HERE/hard_stop.sh}
CREATE_TIMEOUT=${BENCH_CREATE_TIMEOUT:-120}
if ! [[ "$CREATE_TIMEOUT" =~ ^[1-9][0-9]*$ ]]; then CREATE_TIMEOUT=120; fi
CALL_TIMEOUT=${RUNPODCTL_CALL_TIMEOUT:-60}
if ! [[ "$CALL_TIMEOUT" =~ ^[1-9][0-9]*$ ]]; then CALL_TIMEOUT=60; fi
NAME=labmate-bench
IMAGE="runpod/pytorch:1.0.2-cu1281-torch280-ubuntu2404"
DISK_GB=120
GPUS=("NVIDIA L40" "NVIDIA RTX A6000" "NVIDIA L40S" "NVIDIA RTX 6000 Ada Generation")
# BENCH_POD_GPUS="NVIDIA A40,NVIDIA RTX A6000" replaces the list, so a run stays inside its quote.
if [ -n "${BENCH_POD_GPUS:-}" ]; then IFS=, read -r -a GPUS <<< "$BENCH_POD_GPUS"; fi

DRY=0
if [ "${1:-}" = "--dry-run" ]; then DRY=1; shift; fi
HOURS=${1:-}
if ! [[ "$HOURS" =~ ^[0-9]+(\.[0-9]+)?$ ]]; then
  echo "usage: create_pod.sh [--dry-run] <hours>" >&2
  exit 64
fi

if [ "$DRY" = 1 ]; then
  for gpu in "${GPUS[@]}"; do
    echo "dry-run: runpodctl pod create --name $NAME --gpu-id \"$gpu\" --image $IMAGE --container-disk-in-gb $DISK_GB --ports \"22/tcp\" --cloud-type SECURE"
  done
  echo "dry-run: would arm hard stop after $HOURS h"
  echo "dry-run: pod-side backstop: run setup.sh on the pod with BACKSTOP_MINUTES=$(awk -v h="$HOURS" 'BEGIN { printf "%d", h * 60 + 15 }') (it refuses loudly if the pod cannot authenticate)"
  echo "dry-run: no pod created"
  exit 0
fi

command -v runpodctl >/dev/null 2>&1 || { echo "runpodctl not found" >&2; exit 69; }
mkdir -p "$STATE"

# runpodctl with a time limit in seconds ($1). A watchdog forks the command and, on timeout,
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

# Print the pod listing and return 0 only if it is trusted: runpodctl get pod exited 0 in time
# and the output has a line whose first field is exactly ID. Otherwise print nothing, return 1.
list_pods() {
  local out
  out=$(rpc get pod 2>/dev/null) || return 1
  printf '%s\n' "$out" | awk '$1 == "ID" { ok = 1 } END { exit !ok }' || return 1
  printf '%s\n' "$out"
}

# Ids of listed labmate-bench pods, one per line. Returns 1 if the listing is untrusted.
bench_pod_ids() {
  local out
  out=$(list_pods) || return 1
  printf '%s\n' "$out" | awk -v n="$NAME" 'index($0, n) { print $1 }'
}

# Remove a pod the hard stop could not be armed for, and say so loudly. Exits 6.
abort_unarmed() {  # $1 pod id
  echo "ERROR: the hard stop is not running, so pod $1 would bill without a timer. Deleting it now." >&2
  local rc=0 i out last=untrusted
  for i in 1 2 3; do
    rpc remove pod "$1" >&2 2>&1 || rc=$?
    if out=$(list_pods); then
      if printf '%s\n' "$out" | awk -v id="$1" '$1 == id { found = 1 } END { exit !found }'; then
        last=listed
      else
        echo "pod $1 deleted; nothing is billing. Fix the hard stop, then rerun." >&2
        rm -f "$STATE/pod.id"
        exit 6
      fi
    else
      last=untrusted
    fi
    sleep 2
  done
  if [ "$last" = untrusted ]; then
    echo "UNKNOWN: the state of pod $1 could not be confirmed (the pod listing failed or was not trusted). It may still be billing. Run now: runpodctl get pod, then runpodctl remove pod $1" >&2
  else
    echo "STILL RUNNING: could not delete pod $1. Run now: runpodctl remove pod $1" >&2
  fi
  exit 6
}

arm_hard_stop() {  # $1 pod id, $2 minutes
  # Own session (setsid), so closing this terminal or a Ctrl-C here cannot take the timer
  # down with it. perl is there on macOS; setsid on Linux.
  local launcher=()
  if command -v perl >/dev/null 2>&1; then
    launcher=(perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV')
  elif command -v setsid >/dev/null 2>&1; then
    launcher=(setsid)
  else
    echo "warning: neither perl nor setsid found; the hard stop shares this terminal's session" >&2
  fi
  nohup "${launcher[@]}" "$HARD_STOP_BIN" "$1" "$2" > "$STATE/hard_stop.out" 2>&1 < /dev/null &
  local pid=$!
  echo $pid > "$STATE/hard_stop.pid"
  sleep "${HARD_STOP_ARM_WAIT:-1}"
  if ! kill -0 "$pid" 2>/dev/null; then
    abort_unarmed "$1"
  fi
}

record_pod() {  # $1 pod id, $2 price, $3 projected
  # noclobber: never overwrite an existing pod.id
  (set -C; printf '%s\n' "$1" > "$STATE/pod.id") || { echo "refusing to overwrite $STATE/pod.id" >&2; exit 4; }
  local minutes
  minutes=$(awk -v h="$HOURS" 'BEGIN { printf "%d", h * 60 }')
  arm_hard_stop "$1" "$minutes"
  echo "POD $1 PRICE $2 PROJECTED $3"
  echo "hard stop armed: pod $1 in $minutes min (pid $(cat "$STATE/hard_stop.pid"))" >&2
  echo "pod-side backstop: run setup.sh on the pod with BACKSTOP_MINUTES=$(awk -v h="$HOURS" 'BEGIN { printf "%d", h * 60 + 15 }') (it refuses loudly if the pod cannot authenticate)" >&2
}

finish_pod() {  # $1 pod id, $2 price ("-" if unknown)
  local projected="-"
  if [ "$2" != "-" ]; then
    projected=$(awk -v p="$2" -v h="$HOURS" 'BEGIN { printf "%.2f", p * h }')
  fi
  record_pod "$1" "$2" "$projected"
}

if [ -e "$STATE/pod.id" ]; then
  echo "refusing: $STATE/pod.id exists (pod $(cat "$STATE/pod.id")). Check that pod, and remove the file only once it is gone." >&2
  exit 4
fi
if ! EXISTING=$(bench_pod_ids); then
  echo "refusing: cannot list pods (runpodctl get pod failed), so an existing $NAME pod cannot be ruled out" >&2
  exit 5
fi
if [ -n "$EXISTING" ]; then
  echo "refusing: $NAME pod(s) already listed: $(echo $EXISTING)" >&2
  exit 4
fi

for gpu in "${GPUS[@]}"; do
  echo "trying $gpu" >&2
  RC=0
  OUT=$(rpc_with "$CREATE_TIMEOUT" pod create \
    --name "$NAME" --gpu-id "$gpu" --image "$IMAGE" \
    --container-disk-in-gb "$DISK_GB" --ports "22/tcp" --cloud-type SECURE 2>&1) || RC=$?

  if PARSED=$(printf '%s\n' "$OUT" | python3 "$HERE/parse_create.py"); then
    finish_pod "${PARSED%%$'\t'*}" "${PARSED#*$'\t'}"
    exit 0
  fi

  # No id from this create. A silent create may still have made a pod, so list
  # before doing anything else.
  if ! IDS=$(bench_pod_ids); then
    echo "create on $gpu gave no id and pods cannot be listed; stopping. Check runpodctl get pod by hand." >&2
    exit 5
  fi
  COUNT=$(printf '%s' "$IDS" | grep -c . || true)
  if [ "$COUNT" -gt 1 ]; then
    echo "several $NAME pods are listed ($(echo $IDS)); stopping. Resolve by hand." >&2
    exit 5
  fi
  if [ "$COUNT" = 1 ]; then
    echo "create on $gpu gave no id, but pod $IDS is listed; adopting it" >&2
    finish_pod "$IDS" "-"
    exit 0
  fi

  if grep -q '"error"' <<< "$OUT"; then
    echo "no capacity on $gpu: $(printf '%s\n' "$OUT" | head -1 | cut -c1-200)" >&2
    continue
  fi
  echo "create on $gpu gave no usable reply (rc=$RC) and no pod appeared; stopping. Check runpodctl get pod by hand." >&2
  exit 3
done

echo "no GPU available: tried ${GPUS[*]}" >&2
exit 2
