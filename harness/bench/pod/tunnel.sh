#!/usr/bin/env bash
# Mac side: SSH tunnel to the pod. llama-server -> localhost:18000, SearXNG -> localhost:18080.
# Usage: tunnel.sh [--print-cmd] <ip> <port>
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
BENCH=$(cd "$HERE/.." && pwd)
STATE=${BENCH_POD_STATE:-$BENCH/.pod}

PRINT=0
if [ "${1:-}" = "--print-cmd" ]; then PRINT=1; shift; fi
IP=${1:?usage: tunnel.sh [--print-cmd] <ip> <port>}
PORT=${2:?usage: tunnel.sh [--print-cmd] <ip> <port>}
if ! [[ "$PORT" =~ ^[0-9]+$ ]]; then
  echo "port must be a number" >&2
  exit 64
fi

KEY=${RUNPOD_SSH_KEY:-$HOME/.ssh/id_runpod}
CMD=(ssh -i "$KEY" -p "$PORT" -N
  -o ExitOnForwardFailure=yes -o ServerAliveInterval=30 -o StrictHostKeyChecking=accept-new
  -L 18000:127.0.0.1:8000 -L 18080:127.0.0.1:8080
  "root@$IP")

if [ "$PRINT" = 1 ]; then
  echo "${CMD[*]}"
  exit 0
fi

mkdir -p "$STATE"
if [ -f "$STATE/tunnel.pid" ]; then
  kill "$(cat "$STATE/tunnel.pid")" 2>/dev/null || true
fi
nohup "${CMD[@]}" > "$STATE/tunnel.log" 2>&1 &
echo $! > "$STATE/tunnel.pid"
sleep 3
if ! kill -0 "$(cat "$STATE/tunnel.pid")" 2>/dev/null; then
  echo "tunnel exited; see $STATE/tunnel.log" >&2
  exit 1
fi
echo "tunnel up: localhost:18000 -> pod llama-server, localhost:18080 -> pod SearXNG (pid $(cat "$STATE/tunnel.pid"))"
