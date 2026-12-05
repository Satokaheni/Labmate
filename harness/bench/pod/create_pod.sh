#!/usr/bin/env bash
# Mac side: rent the benchmark GPU pod, then arm the hard stop. Tries each GPU once.
# Usage: create_pod.sh [--dry-run] <hours>
#
# Billing safety: refuse if a pod is already recorded or listed. Bound every create
# with a timeout. After any create that yields no id, list pods again before trying
# anything else, and adopt a labmate-bench pod that appeared.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}
HARD_STOP_BIN=${HARD_STOP_BIN:-$HERE/hard_stop.sh}
CREATE_TIMEOUT=${BENCH_CREATE_TIMEOUT:-120}
NAME=labmate-bench
IMAGE="runpod/pytorch:1.0.2-cu1281-torch280-ubuntu2404"
DISK_GB=120
GPUS=("NVIDIA L40" "NVIDIA RTX A6000" "NVIDIA L40S" "NVIDIA RTX 6000 Ada Generation")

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
  echo "dry-run: no pod created"
  exit 0
fi

command -v runpodctl >/dev/null 2>&1 || { echo "runpodctl not found" >&2; exit 69; }
mkdir -p "$STATE"

# Ids of listed labmate-bench pods, one per line. Returns 1 if the listing fails.
bench_pod_ids() {
  local out
  out=$(runpodctl get pod 2>&1) || return 1
  printf '%s\n' "$out" | awk -v n="$NAME" 'index($0, n) { print $1 }'
}

arm_hard_stop() {  # $1 pod id, $2 minutes
  nohup "$HARD_STOP_BIN" "$1" "$2" > "$STATE/hard_stop.out" 2>&1 < /dev/null &
  echo $! > "$STATE/hard_stop.pid"
}

record_pod() {  # $1 pod id, $2 price, $3 projected
  # noclobber: never overwrite an existing pod.id
  (set -C; printf '%s\n' "$1" > "$STATE/pod.id") || { echo "refusing to overwrite $STATE/pod.id" >&2; exit 4; }
  local minutes
  minutes=$(awk -v h="$HOURS" 'BEGIN { printf "%d", h * 60 }')
  arm_hard_stop "$1" "$minutes"
  echo "POD $1 PRICE $2 PROJECTED $3"
  echo "hard stop armed: pod $1 in $minutes min (pid $(cat "$STATE/hard_stop.pid"))" >&2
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
  OUT=$(perl -e 'alarm shift; exec @ARGV' "$CREATE_TIMEOUT" runpodctl pod create \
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
