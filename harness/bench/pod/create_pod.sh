#!/usr/bin/env bash
# Mac side: rent the benchmark GPU pod. Tries each GPU once, in order.
# Usage: create_pod.sh [--dry-run] <hours>
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}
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
    echo "dry-run: runpodctl pod create --name labmate-bench --gpu-id \"$gpu\" --image $IMAGE --container-disk-in-gb $DISK_GB --ports \"22/tcp\" --cloud-type SECURE"
  done
  echo "dry-run: no pod created"
  exit 0
fi

command -v runpodctl >/dev/null 2>&1 || { echo "runpodctl not found" >&2; exit 69; }
mkdir -p "$STATE"

for gpu in "${GPUS[@]}"; do
  echo "trying $gpu" >&2
  OUT=$(runpodctl pod create --name labmate-bench --gpu-id "$gpu" --image "$IMAGE" \
    --container-disk-in-gb "$DISK_GB" --ports "22/tcp" --cloud-type SECURE 2>&1) || true
  if PARSED=$(printf '%s\n' "$OUT" | python3 "$HERE/parse_create.py"); then
    POD_ID=${PARSED%%$'\t'*}
    PRICE=${PARSED#*$'\t'}
    if [ "$PRICE" = "-" ]; then
      PROJECTED="-"
    else
      PROJECTED=$(awk -v p="$PRICE" -v h="$HOURS" 'BEGIN { printf "%.2f", p * h }')
    fi
    printf '%s\n' "$POD_ID" > "$STATE/pod.id"
    echo "POD $POD_ID PRICE $PRICE PROJECTED $PROJECTED"
    echo "start the hard stop: $HERE/hard_stop.sh $POD_ID <minutes>" >&2
    exit 0
  fi
  # A reply that mentions an id but did not parse may be a real pod. Stop rather
  # than try the next GPU, which could create a duplicate.
  if grep -q '"id"' <<< "$OUT"; then
    echo "reply on $gpu has an id but did not parse; stopping to avoid a duplicate pod" >&2
    printf '%s\n' "$OUT" | head -20 >&2
    exit 3
  fi
  echo "no pod on $gpu: $(printf '%s\n' "$OUT" | head -1 | cut -c1-200)" >&2
done

echo "no GPU available: tried ${GPUS[*]}" >&2
exit 2
