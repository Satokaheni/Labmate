"""SearXNG canary and the harness config's searxng_url."""

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import pytest

from labbench import search
from labbench.search import canary, searxng_url


class FakeSearx(ThreadingHTTPServer):
    """Serves /search?format=json with results_per_call[i] results on call i (last one repeats)."""

    def __init__(self, results_per_call: list[int]) -> None:
        self.results_per_call = results_per_call
        self.requests: list[str] = []
        super().__init__(("127.0.0.1", 0), _Handler)

    @property
    def url(self) -> str:
        return f"http://127.0.0.1:{self.server_address[1]}"


class _Handler(BaseHTTPRequestHandler):
    server: FakeSearx

    def do_GET(self) -> None:
        i = len(self.server.requests)
        self.server.requests.append(self.path)
        n = self.server.results_per_call[min(i, len(self.server.results_per_call) - 1)]
        data = json.dumps({"results": [{"url": f"https://e.com/{k}"} for k in range(n)]}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args) -> None:
        pass


@pytest.fixture
def searx():
    servers = []

    def make(results_per_call):
        server = FakeSearx(results_per_call)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        servers.append(server)
        return server

    yield make
    for server in servers:
        server.shutdown()
        server.server_close()


def test_canary_ok_with_results(searx):
    server = searx([3])
    result = canary(server.url)
    assert result == {"ok": True, "attempts": 1, "results": 3, "error": None}
    assert server.requests == ["/search?q=wikipedia&format=json"]


def test_canary_retries_then_fails(searx, monkeypatch):
    sleeps = []
    monkeypatch.setattr(search.time, "sleep", sleeps.append)
    server = searx([0])
    result = canary(server.url, attempts=3, wait_s=30.0)
    assert result["ok"] is False
    assert result["attempts"] == 3
    assert result["results"] == 0
    assert result["error"]
    assert sleeps == [30.0, 30.0]
    assert len(server.requests) == 3


def test_canary_recovers_on_a_later_attempt(searx, monkeypatch):
    monkeypatch.setattr(search.time, "sleep", lambda s: None)
    server = searx([0, 0, 5])
    assert canary(server.url) == {"ok": True, "attempts": 3, "results": 5, "error": None}


def test_canary_reports_an_unreachable_server(monkeypatch):
    monkeypatch.setattr(search.time, "sleep", lambda s: None)
    result = canary("http://127.0.0.1:9", attempts=2, timeout_s=1.0)
    assert result["ok"] is False and result["attempts"] == 2 and result["error"]


def test_searxng_url_reads_config_and_applies_overrides(tmp_path):
    (tmp_path / "harness.toml").write_text('searxng_url = "http://one:1"\n')
    assert searxng_url(tmp_path, []) == "http://one:1"
    assert searxng_url(tmp_path, ["max_iterations=3"]) == "http://one:1"
    sets = ['searxng_url="http://two:2"', "max_iterations=3"]
    assert searxng_url(tmp_path, sets) == "http://two:2"
