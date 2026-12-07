"""bench/search/searxng.sh with fake git, pip and python on PATH: nothing is downloaded."""

import json
import os
import re
import subprocess
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / "search" / "searxng.sh"
LOCK = SCRIPT.with_name("searxng.lock").read_text().strip()

FAKES = {
    "git": r"""#!/usr/bin/env bash
echo "git $*" >> "$FAKE_LOG"
if [ "$1" = "init" ]; then mkdir -p "${@: -1}/.git"; fi
exit 0
""",
    "python3": r"""#!/usr/bin/env bash
echo "python3 $*" >> "$FAKE_LOG"
if [ "$1" = "-m" ] && [ "$2" = "venv" ]; then
  mkdir -p "$3/bin"
  printf '#!/usr/bin/env bash\necho "pip $*" >> "$FAKE_LOG"\n' > "$3/bin/pip"
  printf '#!/usr/bin/env bash\necho "venv-python $*" >> "$FAKE_LOG"\nexec sleep 30\n' > "$3/bin/python"
  chmod +x "$3/bin/pip" "$3/bin/python"
fi
exit 0
""",
    "openssl": "#!/usr/bin/env bash\necho deadbeefdeadbeef\n",
}


@pytest.fixture
def env(tmp_path):
    bindir = tmp_path / "bin"
    bindir.mkdir()
    for name, body in FAKES.items():
        exe = bindir / name
        exe.write_text(body)
        exe.chmod(0o755)
    bench = tmp_path / "bench"
    bench.mkdir()
    return {
        **os.environ,
        "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}",
        "LABMATE_BENCH_DIR": str(bench),
        "FAKE_LOG": str(tmp_path / "fake.log"),
    }


def sh(env, *args, **overrides):
    merged = {**env, **overrides}
    merged = {k: v for k, v in merged.items() if v is not None}
    return subprocess.run(
        ["bash", str(SCRIPT), *args], capture_output=True, text=True, env=merged, timeout=60
    )


def fake_log(env):
    path = Path(env["FAKE_LOG"])
    return path.read_text() if path.exists() else ""


def test_settings_bind_localhost_only_with_json_and_no_limiter(env):
    result = sh(env, "install")
    assert result.returncode == 0, result.stderr
    text = (Path(env["LABMATE_BENCH_DIR"]) / "searxng" / "settings.yml").read_text()
    assert 'bind_address: "127.0.0.1"' in text
    assert "port: 8888" in text
    assert re.search(r"formats:\n    - html\n    - json\n", text)
    assert "limiter: false" in text and "image_proxy: false" in text
    assert "use_default_settings: true" in text
    assert 'secret_key: "deadbeefdeadbeef"' in text
    assert "0.0.0.0" not in text


ENGINES = """engines:
  - name: duckduckgo
    disabled: true
  - name: google cse
    disabled: true
  - name: brave
    disabled: false
  - name: mojeek
    disabled: false
  - name: startpage
    disabled: false
  - name: bing
    disabled: false
  - name: wikipedia
    disabled: false
"""


def test_settings_turn_off_duckduckgo_and_google_cse_and_turn_on_bing_and_brave(env):
    # S3: the two default web engines answered the home IP with CAPTCHAs and "too many
    # requests" (decision 013).
    result = sh(env, "install")
    assert result.returncode == 0, result.stderr
    text = (Path(env["LABMATE_BENCH_DIR"]) / "searxng" / "settings.yml").read_text()
    assert "\n" + ENGINES in text
    assert text.count("engines:") == 1


def test_install_uses_the_locked_commit(env):
    assert re.fullmatch(r"[0-9a-f]{40}", LOCK)
    result = sh(env, "install")
    assert result.returncode == 0, result.stderr
    log = fake_log(env)
    assert f"fetch -q --depth 1 https://github.com/searxng/searxng {LOCK}" in log
    assert f"checkout -q {LOCK}" in log
    assert "python3 -m venv" in log
    assert "pip install -q -U pip setuptools wheel pyyaml msgspec typing-extensions pybind11" in log
    assert "pip install -q --use-pep517 --no-build-isolation -e ." in log


def test_install_keeps_an_existing_secret_key(env):
    sh(env, "install")
    settings = Path(env["LABMATE_BENCH_DIR"]) / "searxng" / "settings.yml"
    settings.write_text(settings.read_text().replace("deadbeefdeadbeef", "kept"))
    assert sh(env, "install").returncode == 0
    assert 'secret_key: "kept"' in settings.read_text()


@pytest.mark.parametrize("cmd", ["install", "start", "stop", "status"])
def test_every_command_needs_the_bench_dir(env, cmd):
    result = sh(env, cmd, LABMATE_BENCH_DIR=None)
    assert result.returncode == 2
    assert "LABMATE_BENCH_DIR" in result.stderr
    assert fake_log(env) == ""


def test_unknown_command_is_a_usage_error(env):
    assert sh(env, "frobnicate").returncode == 2


def test_start_refuses_a_second_copy_and_stop_ends_it(env):
    assert sh(env, "install").returncode == 0
    d = Path(env["LABMATE_BENCH_DIR"]) / "searxng"
    first = sh(env, "start")
    assert first.returncode == 0, first.stderr
    pid = int((d / "searxng.pid").read_text())
    try:
        os.kill(pid, 0)
        second = sh(env, "start")
        assert second.returncode == 1
        assert "already running" in second.stderr
        assert int((d / "searxng.pid").read_text()) == pid
    finally:
        stopped = sh(env, "stop")
    assert stopped.returncode == 0 and not (d / "searxng.pid").exists()
    end = time.time() + 5
    while time.time() < end:  # the kill is asynchronous
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            break
        time.sleep(0.05)
    else:
        pytest.fail("SearXNG was not stopped")


def test_start_replaces_a_stale_pid_file(env):
    assert sh(env, "install").returncode == 0
    d = Path(env["LABMATE_BENCH_DIR"]) / "searxng"
    (d / "searxng.pid").write_text("999999")
    try:
        assert sh(env, "start").returncode == 0
        assert (d / "searxng.pid").read_text().strip() != "999999"
    finally:
        sh(env, "stop")


def test_start_before_install_says_so(env):
    result = sh(env, "start")
    assert result.returncode == 1 and "not installed" in result.stderr


def test_stop_without_a_pid_file_is_a_no_op(env):
    result = sh(env, "stop")
    assert result.returncode == 0
    assert "not running" in result.stdout


class _Handler(BaseHTTPRequestHandler):
    def do_GET(self):  # noqa: N802
        body = json.dumps({"results": [{"url": "u"}] * self.server.n}).encode()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        pass


@pytest.fixture
def searx():
    servers = []

    def make(n):
        server = ThreadingHTTPServer(("127.0.0.1", 0), _Handler)
        server.n = n
        Thread(target=server.serve_forever, daemon=True).start()
        servers.append(server)
        return f"http://127.0.0.1:{server.server_port}"

    yield make
    for s in servers:
        s.shutdown()


def test_status_runs_the_canary(env, searx):
    py = {"LABMATE_PYTHON": sys.executable}
    ok = sh(env, "status", SEARXNG_URL=searx(3), **py)
    assert ok.returncode == 0, ok.stderr
    assert ok.stdout.strip() == "ok"
    down = sh(env, "status", SEARXNG_URL=searx(0), **py)
    assert down.returncode == 1
    assert down.stdout.strip() == "no results"
    refused = sh(env, "status", SEARXNG_URL="http://127.0.0.1:1", **py)
    assert refused.returncode == 1
    assert "URLError" in refused.stdout
