#!/usr/bin/env bash
# Pod side: llama.cpp b12942, native SearXNG (started in the background), and the
# GGUFs pinned in models.lock. Usage: setup.sh [--backstop-only] [models.lock path]
#
# Optional pod-side backstop: with BACKSTOP_MINUTES set, a background timer on the pod deletes
# the pod after that many minutes (runpodctl pod delete, else the legacy remove pod; up to 5
# attempts, BACKSTOP_RETRY_S apart), in case the Mac side hard stop never fires. A stopped pod
# still bills for disk, so it deletes. It refuses to arm without RUNPOD_POD_ID, and first checks
# that runpodctl on the pod can read its own pod; if not it prints BACKSTOP NOT ARMED (exit 65
# with --backstop-only) and the Mac-side hard stop is the only timer. Pass
# hours*60+15 (create_pod.sh prints it). --backstop-only arms just that.
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
W=${W:-/root/work}
BACKSTOP_ONLY=0
if [ "${1:-}" = "--backstop-only" ]; then BACKSTOP_ONLY=1; shift; fi
LOCK=${1:-$HERE/models.lock}
LLAMA_URL=https://github.com/ggml-org/llama.cpp/releases/download/b12942

# Validate the backstop before anything is created or downloaded.
if [ -n "${BACKSTOP_MINUTES:-}" ]; then
  if ! [[ "$BACKSTOP_MINUTES" =~ ^[0-9]+$ ]]; then
    echo "BACKSTOP_MINUTES must be a whole number" >&2
    exit 64
  fi
  if ! [[ "${BACKSTOP_RETRY_S:-60}" =~ ^[0-9]+$ ]]; then
    echo "BACKSTOP_RETRY_S must be a whole number" >&2
    exit 64
  fi
  if [ -z "${RUNPOD_POD_ID:-}" ]; then
    echo "RUNPOD_POD_ID is empty or unset, so the backstop would not know which pod to delete; not arming it" >&2
    exit 64
  fi
fi

mkdir -p "$W/logs" "$W/gguf" "$W/llama2"

# Test the pod's own access before arming: a pod-side runpodctl that cannot authenticate would
# make the timer pretend to protect the pod. Authorized needs positive evidence: exit 0, no
# "unauthorized" or line starting "error" (any case), AND a listing line whose first field is
# exactly this pod's id. Anything else refuses loudly and does not arm; the Mac-side hard stop
# is then the only timer. Here-strings, not pipes, so nothing can die on SIGPIPE under pipefail.
ARM=0
if [ -n "${BACKSTOP_MINUTES:-}" ]; then
  refuse() {  # $1 reason in parentheses
    echo "BACKSTOP NOT ARMED: runpodctl on this pod cannot read pod $RUNPOD_POD_ID ($1). The Mac-side hard stop is the only timer." >&2
    if [ "$BACKSTOP_ONLY" = 1 ]; then exit 65; fi
  }
  if ! command -v timeout >/dev/null 2>&1; then
    refuse "no timeout command, so the delete could hang"
  else
    probe=$(timeout -k 5 30 runpodctl get pod "$RUNPOD_POD_ID" 2>&1) && probe_rc=0 || probe_rc=$?
    if [ "$probe_rc" -eq 0 ] \
      && ! grep -Eiq 'unauthorized|^error' <<<"$probe" \
      && awk -v id="$RUNPOD_POD_ID" '$1 == id { f = 1 } END { exit !f }' <<<"$probe"; then
      ARM=1
    else
      first=$(grep -Ei -m1 'error|unauthorized' <<<"$probe" || true)
      [ -n "$first" ] || first=$(sed -n 1p <<<"$probe")
      [ -n "$first" ] || first="exit status $probe_rc, no output"
      refuse "$first"
    fi
  fi
fi

if [ "$ARM" = 1 ]; then
  # Success is not a reason to stop: a successful delete kills this container, so a loop that
  # is still running means the pod survived.
  nohup env POD="$RUNPOD_POD_ID" DELAY="$((10#$BACKSTOP_MINUTES * 60))" RETRY_S="${BACKSTOP_RETRY_S:-60}" sh -c '
    sleep "$DELAY"
    i=0
    while [ "$i" -lt 5 ]; do
      i=$((i + 1))
      if command -v timeout >/dev/null 2>&1; then
        timeout -k 10 60 runpodctl pod delete "$POD" || timeout -k 10 60 runpodctl remove pod "$POD"
      else
        runpodctl pod delete "$POD" || runpodctl remove pod "$POD"
      fi
      if [ "$i" -lt 5 ]; then sleep "$RETRY_S"; fi
    done
  ' > "$W/logs/backstop.log" 2>&1 < /dev/null &
  echo "backstop armed: this pod deletes itself in $BACKSTOP_MINUTES min (read access to pod $RUNPOD_POD_ID verified; delete access cannot be checked without deleting)"
fi
if [ "$BACKSTOP_ONLY" = 1 ]; then exit 0; fi

export HF_HOME=$W/hf

# llama.cpp: the tarballs extract to llama-b12942/ and cudart-llama-b12942-.../ (as serve.sh expects)
cd "$W/llama2"
[ -f llama.tgz ] || curl -fsSL -o llama.tgz "$LLAMA_URL/llama-b12942-bin-ubuntu-cuda-12.8-x64.tar.gz"
[ -f cudart.tgz ] || curl -fsSL -o cudart.tgz "$LLAMA_URL/cudart-llama-b12942-bin-ubuntu-cuda-12.8-x64.tar.gz"
[ -d llama-b12942 ] || tar xzf llama.tgz
[ -d cudart-llama-b12942-bin-ubuntu-cuda-12.8-x64 ] || tar xzf cudart.tgz
echo "LLAMA_DONE" >> "$W/logs/setup.log"

# SearXNG runs natively (no Docker), JSON format on, limiter off, bound to 127.0.0.1:8080.
# Built in the background; its own log says when it is up.
(
  apt-get update -qq >/dev/null
  apt-get install -y -qq python3-dev python3-babel python3-venv build-essential libxslt1-dev \
    zlib1g-dev libffi-dev libssl-dev git >/dev/null
  mkdir -p "$W/searxng" && cd "$W/searxng"
  [ -d searxng-src ] || git clone -q --depth 1 https://github.com/searxng/searxng searxng-src
  [ -d searx-pyenv ] || python3 -m venv searx-pyenv
  searx-pyenv/bin/pip install -q -U pip setuptools wheel pyyaml msgspec typing-extensions pybind11
  (cd searxng-src && ../searx-pyenv/bin/pip install -q --use-pep517 --no-build-isolation -e .)
  printf 'use_default_settings: true\ngeneral:\n  debug: false\n  instance_name: "labmate-searxng"\nsearch:\n  safe_search: 0\n  autocomplete: "duckduckgo"\n  formats:\n    - html\n    - json\nserver:\n  bind_address: "127.0.0.1"\n  port: 8080\n  secret_key: "%s"\n  limiter: false\n  image_proxy: false\n' "$(openssl rand -hex 32)" > settings.yml
  cd searxng-src && SEARXNG_SETTINGS_PATH="$W/searxng/settings.yml" \
    nohup ../searx-pyenv/bin/python -m searx.webapp > "$W/logs/searxng.log" 2>&1 &
  echo "SEARXNG_STARTED"
) > "$W/logs/searxng-setup.log" 2>&1 &

# Pinned GGUFs from models.lock
# The pod image's system Python is PEP 668 externally managed; the variable (not the flag, which
# an older pip rejects) lets this one install through. No venv: python3-venv arrives via the
# SearXNG subshell's background apt-get.
PIP_BREAK_SYSTEM_PACKAGES=1 pip install -q "huggingface-hub==1.16.1" hf_transfer
export HF_HUB_ENABLE_HF_TRANSFER=1
python3 - "$LOCK" "$W/gguf" <<'PY'
import pathlib
import sys

from huggingface_hub import hf_hub_download

lock, out = pathlib.Path(sys.argv[1]), sys.argv[2]
for line in lock.read_text().splitlines():
    line = line.strip()
    if not line or line.startswith("#"):
        continue
    spec, fname = line.split()
    repo, rev = spec.split("@")
    path = hf_hub_download(repo, fname, revision=rev, local_dir=out)
    print("GOT", fname, path, flush=True)
PY
echo "GGUF_DONE" >> "$W/logs/setup.log"
echo "setup done; SearXNG status in $W/logs/searxng-setup.log"
