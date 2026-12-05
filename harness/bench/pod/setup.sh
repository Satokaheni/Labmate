#!/usr/bin/env bash
# Pod side: llama.cpp b12942, native SearXNG (started in the background), and the
# GGUFs pinned in models.lock. Usage: setup.sh [models.lock path]
set -euo pipefail

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
W=${W:-/root/work}
LOCK=${1:-$HERE/models.lock}
LLAMA_URL=https://github.com/ggml-org/llama.cpp/releases/download/b12942

mkdir -p "$W/logs" "$W/gguf" "$W/llama2"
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
pip install -q "huggingface-hub==1.16.1" hf_transfer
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
