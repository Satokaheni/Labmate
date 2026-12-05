#!/usr/bin/env bash
# Pod side: start llama-server with the benchmark's fixed flags, wait for /health,
# then write server-info.json. Usage: serve.sh [--print-cmd] <gguf> [sampler args...]
set -euo pipefail

W=${W:-/root/work}
LLAMA_DIR=$W/llama2/llama-b12942
CUDART_DIR=$W/llama2/cudart-llama-b12942-bin-ubuntu-cuda-12.8-x64
GGUF_DIR=$W/gguf
LOG_DIR=$W/logs

PRINT=0
if [ "${1:-}" = "--print-cmd" ]; then PRINT=1; shift; fi
GGUF=${1:?usage: serve.sh [--print-cmd] <gguf> [sampler args...]}
shift
case "$GGUF" in
  /*) MODEL=$GGUF ;;
  *) MODEL=$GGUF_DIR/$GGUF ;;
esac

CMD=("$LLAMA_DIR/llama-server" -m "$MODEL" --host 127.0.0.1 --port 8000 --metrics
  --parallel 2 --ctx-size 131072 -ngl 999
  --cache-type-k q8_0 --cache-type-v q8_0
  -fa on --swa-full --jinja --api-key not-needed "$@")

if [ "$PRINT" = 1 ]; then
  echo "LD_LIBRARY_PATH=$LLAMA_DIR:$CUDART_DIR ${CMD[*]}"
  exit 0
fi

pkill -x llama-server 2>/dev/null || true
sleep "${SERVE_SETTLE_S:-3}"
export LD_LIBRARY_PATH="$LLAMA_DIR:$CUDART_DIR"
mkdir -p "$LOG_DIR"
LOG=$LOG_DIR/server-$(basename "$MODEL").log
nohup "${CMD[@]}" > "$LOG" 2>&1 &
SERVER_PID=$!

OK=0
for _ in $(seq 1 240); do
  if curl -fsS http://127.0.0.1:8000/health 2>/dev/null | grep -q '"ok"'; then
    OK=1
    break
  fi
  if ! kill -0 "$SERVER_PID" 2>/dev/null; then
    echo "llama-server exited; see $LOG" >&2
    exit 1
  fi
  sleep 3
done
if [ "$OK" != 1 ]; then
  echo "timed out waiting for /health; see $LOG" >&2
  exit 1
fi

NCTX=$(grep -oE 'n_ctx_slot *= *[0-9]+' "$LOG" | head -1 | grep -oE '[0-9]+$' || true)
if [ -z "$NCTX" ]; then
  echo "could not find n_ctx_slot in $LOG; server-info.json not written (the recorded context size must be real, not 0)" >&2
  exit 1
fi
SHA=$(sha256sum "$MODEL" | cut -d' ' -f1)
# The recorded argv is the real one: the array llama-server was launched with, sampler args
# and all, passed through as arguments.
SI_BUILD=b12942 SI_NCTX=$NCTX SI_SHA=$SHA SI_GGUF=$(basename "$MODEL") SI_OUT=$W/server-info.json \
  python3 -c '
import json, os, sys
argv = sys.argv[1:]
info = {
    "llama_cpp_build": os.environ["SI_BUILD"],
    "n_ctx_slot": int(os.environ["SI_NCTX"]),
    "gguf": os.environ["SI_GGUF"],
    "gguf_sha256": os.environ["SI_SHA"],
    "argv": argv,
    "flags": " ".join(argv[1:]),
}
with open(os.environ["SI_OUT"], "w") as f:
    json.dump(info, f, indent=2)
' "${CMD[@]}"
echo "server up: $(basename "$MODEL"), n_ctx_slot=$NCTX, info in $W/server-info.json"
