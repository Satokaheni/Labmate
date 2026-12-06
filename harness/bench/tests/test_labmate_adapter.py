"""The runner drives the real labmate binary against a scripted OpenAI-compatible mock server."""

import json
import shutil
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import pytest

from labbench import runner
from labbench.runner import load_results, run_trials

FIXED_BUGGY = '''def average(nums):
    """Return the arithmetic mean of a list of numbers."""
    total = 0
    for x in nums:
        total += x
    return total / len(nums)
'''


def _chunk(delta: dict, finish: str | None = None) -> str:
    return json.dumps({"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})


def _tool_call_stream(call_id: str, name: str, arguments: dict) -> str:
    start = {
        "tool_calls": [
            {
                "index": 0,
                "id": call_id,
                "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)},
            }
        ]
    }
    usage = json.dumps({"choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 20}})
    parts = [_chunk(start), _chunk({}, "tool_calls"), usage]
    return "".join(f"data: {p}\n\n" for p in parts) + "data: [DONE]\n\n"


class _MockModel(ThreadingHTTPServer):
    """Answers /v1/chat/completions: read the file, write the g1 fix, run it in a shell, finish."""

    def __init__(self) -> None:
        self.requests: list[dict] = []
        self.lock = threading.Lock()
        super().__init__(("127.0.0.1", 0), _Handler)


class _Handler(BaseHTTPRequestHandler):
    server: _MockModel

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        with self.server.lock:
            self.server.requests.append(json.loads(body))
            n = len(self.server.requests)
        if self.path != "/v1/chat/completions":
            self.send_error(404)
            return
        if n == 1:
            # The read-before-edit guard denies a write to a file the model has not read.
            payload = _tool_call_stream("call_1", "read_file", {"path": "ab_buggy.py"})
        elif n == 2:
            payload = _tool_call_stream(
                "call_2", "write_file", {"path": "ab_buggy.py", "content": FIXED_BUGGY}
            )
        elif n == 3:
            payload = _tool_call_stream(
                "call_3",
                "shell",
                {
                    "command": 'python3 -c "from ab_buggy import average; assert average([1,2,3]) == 2"'
                },
            )
        else:
            payload = _tool_call_stream("call_4", "finish", {"answer": "Removed the stray + 1."})
        data = payload.encode()
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args) -> None:
        pass


@pytest.fixture
def mock_model():
    server = _MockModel()
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    yield server
    server.shutdown()
    server.server_close()


def _config_for(tmp_path: Path, port: int) -> Path:
    cfg = tmp_path / "config"
    shutil.copytree(runner.DEFAULT_HARNESS_CONFIG, cfg)
    (cfg / "models.toml").write_text(
        f"""[mock]
provider = "openai"
base_url = "http://127.0.0.1:{port}/v1"
auth = {{ api_key = "not-needed" }}
context_window = 65536
max_tokens = 1024
turn_budget = 0
min_budget = 0
samplers = {{ temperature = 0.0 }}
"""
    )
    return cfg


@pytest.mark.skipif(
    not runner.LABMATE_BIN.is_file(),
    reason="labmate binary not built: run cargo build --release in harness/",
)
def test_labmate_adapter_against_mock(tmp_path, mock_model):
    out = tmp_path / "run"
    run_trials(
        harness="labmate",
        goals=["g1"],
        trials=1,
        out=out,
        model="mock",
        plumbing=True,
        harness_config=_config_for(tmp_path, mock_model.server_address[1]),
    )
    rows = load_results(out)
    assert len(rows) == 1
    row = rows[0]
    assert row["check"]["pass"] is True
    assert row["harness"]["model_calls"] == 4
    assert row["status"] == "done"
    # The thinking budget is sent on every request (decision 004).
    assert len(mock_model.requests) == 4
    assert all("thinking_budget_tokens" in r for r in mock_model.requests)


def test_labmate_preset_fails_clearly_when_not_built(tmp_path, monkeypatch):
    monkeypatch.setattr(runner, "LABMATE_BIN", tmp_path / "missing" / "labmate")
    with pytest.raises(ValueError, match="cargo build --release in harness/"):
        run_trials(harness="labmate", goals=["g1"], trials=1, out=tmp_path / "run", model="m")
    assert not (tmp_path / "run").exists()


def test_e1_skipped_when_base_missing(tmp_path, monkeypatch, capsys):
    monkeypatch.setenv("LABMATE_BENCH_DIR", str(tmp_path / "bench-dir"))
    out = tmp_path / "run"
    run_trials(harness="stub", goals=["e1"], trials=1, out=out)
    assert load_results(out) == []
    assert "make_e1.py build" in capsys.readouterr().err
