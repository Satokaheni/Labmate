"""Trial runner: one harness subprocess per trial, fresh fixtures, timeout kills the group, judging."""

import hashlib
import json
import os
import shlex
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

import pytest

from labbench import judge, runner
from labbench.runner import load_goals, load_results, render_prompt, run_trials, trial_dir
from labbench.stats import summary_text

STUB = Path(__file__).resolve().parents[1] / "stub" / "stub_harness.py"


def _stub(mode: str) -> str:
    return f"{shlex.quote(sys.executable)} {shlex.quote(str(STUB))} --mode {mode}"


STUB_GOOD = _stub("good")
STUB_IDLE = _stub("idle")
STUB_HANG = _stub("hang")
STUB_DIRTY = _stub("dirty")
STUB_EXIT2 = _stub("exit2")
STUB_MODEL_ERROR = _stub("model_error")


def _alive(pid: int) -> bool:
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    return True


def test_stub_good_passes_every_goal(tmp_path):
    run_trials(harness=STUB_GOOD, goals=["g1", "g3", "g4", "g5"], trials=2, out=tmp_path / "r")
    rows = load_results(tmp_path / "r")
    assert len(rows) == 8 and all(r["check"]["pass"] for r in rows)


def test_stub_idle_fails(tmp_path):
    run_trials(harness=STUB_IDLE, goals=["g1", "g3", "g4", "g5"], trials=1, out=tmp_path / "r")
    rows = load_results(tmp_path / "r")
    assert len(rows) == 4 and not any(r["check"]["pass"] for r in rows)


def test_cap_kills_process_group(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_HANG, goals=["g1"], trials=1, out=out, cap_s=2)
    (row,) = load_results(out)
    assert row["timed_out"] is True
    pids = json.loads((trial_dir(out, "g1", 1) / "stub_state.json").read_text())["pids"]
    deadline = time.monotonic() + 5
    while any(_alive(pid) for pid in pids.values()) and time.monotonic() < deadline:
        time.sleep(0.05)
    assert not any(_alive(pid) for pid in pids.values())


def test_each_trial_gets_fresh_fixtures(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_DIRTY, goals=["g1"], trials=2, out=out)
    state = json.loads((trial_dir(out, "g1", 2) / "stub_state.json").read_text())
    assert state["junk_existed_at_start"] is False


def test_judged_goal_pending_until_judged(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=out)
    (row,) = load_results(out)
    assert row["judge"] == "pending"
    assert "0/1" in summary_text([out])
    judge.record(out, "g2", 1, "pass", "two distinct measures, cited, recommendation given")
    (row,) = load_results(out)
    assert row["judge"] == "pass"
    assert "1/1" in summary_text([out])


def test_plumbing_runs_excluded_from_table(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, plumbing=True)
    (row,) = load_results(out)
    assert row["plumbing"] is True
    text = summary_text([out])
    assert "plumbing check" in text
    assert "passes/n" not in text


def test_run_refuses_nonempty_out(tmp_path):
    out = tmp_path / "r"
    out.mkdir()
    (out / "keep.txt").write_text("old run")
    with pytest.raises(ValueError, match="non-empty"):
        run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    assert (out / "keep.txt").read_text() == "old run"
    assert not (out / "results.jsonl").exists()


def test_judge_rejects_unknown_trial_without_writing(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=out)
    with pytest.raises(ValueError):
        judge.record(out, "g2", 9, "pass", "no such trial")
    assert not (out / "judge").exists()


def test_judge_rejects_unjudged_goal_without_writing(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    with pytest.raises(ValueError, match="not judged"):
        judge.record(out, "g1", 1, "pass", "g1 is not a judged goal")
    assert not (out / "judge").exists()


def test_per_goal_trials_default_from_goals_toml(tmp_path):
    out = tmp_path / "defaults"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=None, out=out)
    assert len(load_results(out)) == load_goals()["g1"]["trials"]
    override = tmp_path / "override"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=override)
    assert len(load_results(override)) == 1


def test_prompt_with_braces_is_substituted_literally():
    template = 'Write {ws}/skeleton.tex with \\begin{document} and {a} {"}'
    assert render_prompt(template, Path("/w")) == (
        'Write /w/skeleton.tex with \\begin{document} and {a} {"}'
    )


def test_price_per_hour_is_stored_and_drives_cost(tmp_path):
    out = tmp_path / "priced"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, price_per_hour=10.0)
    assert json.loads((out / "meta.json").read_text())["price_per_hour"] == 10.0
    assert "cost $" in summary_text([out])
    unpriced = tmp_path / "unpriced"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=unpriced)
    assert "cost" not in summary_text([unpriced])


def _stub_argv(out: Path, goal: str = "g1", trial: int = 1) -> dict:
    return json.loads((trial_dir(out, goal, trial) / "stub_argv.json").read_text())


# C1: a relative --out must not put relative paths into the goal prompt.
def test_relative_out_gives_absolute_workspace_in_prompt(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=Path("bench/runs/smoke"))
    rec = _stub_argv(tmp_path / "bench" / "runs" / "smoke")
    ws = Path(rec["workspace"])
    assert ws.is_absolute() and ws.parent.parent.parent == (tmp_path / "bench/runs/smoke").resolve()
    assert str(ws / "ab_buggy.py") in rec["goal"]
    assert "bench/runs/smoke/trials" in rec["goal"] and rec["goal"].split("Review ")[1][0] == "/"
    meta = json.loads((tmp_path / "bench/runs/smoke/meta.json").read_text())
    assert meta["run_id"] == "smoke"


def test_out_naming_an_existing_file_is_a_clear_error(tmp_path):
    out = tmp_path / "afile"
    out.write_text("not a directory")
    with pytest.raises(ValueError, match="existing file"):
        run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    assert out.read_text() == "not a directory"


# I1: the harness gets its own deadline, a margin below the runner's cap.
def test_runner_passes_deadline_a_margin_below_the_cap(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, cap_s=600)
    rec = _stub_argv(out)
    assert rec["deadline_s"] == 580
    assert ["--deadline-s", "580"] == rec["argv"][rec["argv"].index("--deadline-s") :][:2]


def test_deadline_margin_has_a_floor_of_30_seconds(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, cap_s=40)
    assert _stub_argv(out)["deadline_s"] == 30


# I2b: Ctrl-C (or any exception) inside communicate() must not orphan the trial's process.
def _boom_popen(marker: str):
    class BoomPopen(subprocess.Popen):
        def communicate(self, *a, **kw):
            if marker in str(self.args):
                deadline = time.monotonic() + 10
                while not Path(os.environ["BOOM_WAIT_FILE"]).exists():
                    assert time.monotonic() < deadline, "child never started"
                    time.sleep(0.05)
                raise KeyboardInterrupt
            return super().communicate(*a, **kw)

    return BoomPopen


def _wait_dead(pids, timeout=8.0):
    deadline = time.monotonic() + timeout
    while any(_alive(p) for p in pids) and time.monotonic() < deadline:
        time.sleep(0.05)
    return not any(_alive(p) for p in pids)


def test_exception_in_communicate_kills_the_trial_group(tmp_path, monkeypatch):
    out = tmp_path / "r"
    monkeypatch.setenv("BOOM_WAIT_FILE", str(trial_dir(out, "g1", 1) / "stub_state.json"))
    monkeypatch.setattr(subprocess, "Popen", _boom_popen("stub_harness.py"))
    with pytest.raises(KeyboardInterrupt):
        run_trials(harness=STUB_HANG, goals=["g1"], trials=1, out=out)
    pids = json.loads((trial_dir(out, "g1", 1) / "stub_state.json").read_text())["pids"]
    assert _wait_dead(pids.values()), f"orphaned: {pids}"


# I5: the record proves what was measured.
def _write_config(tmp_path: Path, models_toml: str) -> Path:
    cfg = tmp_path / "cfg"
    (cfg / "prompts").mkdir(parents=True)
    (cfg / "models.toml").write_text(models_toml)
    (cfg / "harness.toml").write_text('tools = ["shell"]\nsystem_prompt = "prompts/system.md"\n')
    (cfg / "prompts" / "system.md").write_text("You are a test prompt {workspace} {tools}.")
    return cfg


MODELS_OPENAI = '[m]\nprovider = "openai"\nbase_url = "http://127.0.0.1:1/v1"\n'
MODELS_CLAUDE = '[cc]\nprovider = "claude_cli"\ncli_command = "claude"\neffort = "low"\n'


def test_run_dir_holds_a_copy_of_the_harness_config(tmp_path):
    cfg = _write_config(tmp_path, MODELS_OPENAI)
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, harness_config=cfg)
    assert (out / "config" / "models.toml").read_text() == MODELS_OPENAI
    assert (out / "config" / "prompts" / "system.md").is_file()
    # later edits to the live config do not touch the recorded copy
    (cfg / "models.toml").write_text("changed")
    assert (out / "config" / "models.toml").read_text() == MODELS_OPENAI


def _git(repo: Path, *args: str) -> str:
    env = {
        **os.environ,
        "GIT_AUTHOR_NAME": "t",
        "GIT_AUTHOR_EMAIL": "t@t",
        **{"GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@t"},
    }
    return subprocess.run(
        ["git", "-C", str(repo), *args], check=True, capture_output=True, text=True, env=env
    ).stdout


def test_git_state_reports_commit_and_dirty_tree(tmp_path):
    repo = tmp_path / "repo"
    (repo / "harness").mkdir(parents=True)
    _git(repo, "init", "-q")
    (repo / "harness" / "a.rs").write_text("fn main() {}\n")
    _git(repo, "add", ".")
    _git(repo, "-c", "commit.gpgsign=false", "commit", "-qm", "init")
    clean = runner.git_state(repo / "harness")
    assert clean["dirty"] is False and clean["status"] == "" and len(clean["commit"]) == 40
    (repo / "harness" / "a.rs").write_text("fn main() { 1; }\n")
    (repo / "harness" / "new.rs").write_text("x")
    dirty = runner.git_state(repo / "harness")
    assert dirty["dirty"] is True
    assert " M harness/a.rs" in dirty["status"] and "?? harness/new.rs" in dirty["status"]
    assert dirty["commit"] == clean["commit"]


def test_meta_records_git_state(tmp_path):
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    meta = json.loads((out / "meta.json").read_text())
    assert isinstance(meta["dirty"], bool)
    assert "git_status" in meta and "harness_commit" in meta


def test_binary_info_hashes_and_flags_newer_sources(tmp_path):
    binary = tmp_path / "labmate"
    binary.write_bytes(b"binary-bytes")
    crates = tmp_path / "crates" / "lm-core" / "src"
    crates.mkdir(parents=True)
    old, new = crates / "old.rs", crates / "new.rs"
    old.write_text("a")
    new.write_text("b")
    (crates / "notes.txt").write_text("not rust")
    os.utime(binary, (1_000_000, 1_000_000))
    os.utime(old, (900_000, 900_000))
    os.utime(new, (1_000_500, 1_000_500))
    os.utime(crates / "notes.txt", (2_000_000, 2_000_000))
    info = runner.binary_info(binary, tmp_path / "crates")
    assert info["sha256"] == hashlib.sha256(b"binary-bytes").hexdigest()
    assert info["mtime"] == 1_000_000
    assert info["newer_sources"] == [str(new)]
    os.utime(new, (999_000, 999_000))
    assert runner.binary_info(binary, tmp_path / "crates")["newer_sources"] == []


def test_labmate_run_records_binary_and_warns_when_stale(tmp_path, monkeypatch, capsys):
    fake = tmp_path / "labmate-fake"
    fake.write_text("#!/bin/sh\nexit 0\n")
    fake.chmod(0o755)
    monkeypatch.setattr(runner, "LABMATE_BIN", fake)
    monkeypatch.setattr(
        runner,
        "binary_info",
        lambda b, c: {"path": str(b), "sha256": "abc", "mtime": 1, "newer_sources": ["x.rs"]},
    )
    out = tmp_path / "r"
    run_trials(
        harness="labmate",
        goals=["g1"],
        trials=1,
        out=out,
        model="m",
        harness_config=_write_config(tmp_path, MODELS_OPENAI),
        plumbing=True,
    )
    meta = json.loads((out / "meta.json").read_text())
    assert meta["binary"]["sha256"] == "abc"
    assert any("newer than the binary" in w for w in meta["warnings"])
    assert "newer than the binary" in capsys.readouterr().err


@pytest.mark.parametrize(
    "model,gguf,warns",
    [
        ("gemma4-26b-a4b", "Qwen3.8-27B-UD-Q4_K_M.gguf", True),
        ("qwen38-27b", "gemma-4-26B-A4B-it-UD-Q4_K_XL.gguf", True),
        ("gemma4-26b-a4b", "gemma-4-26B-A4B-it-UD-Q4_K_XL.gguf", False),
        ("qwen38-27b", "Qwen3.8-27B-UD-Q4_K_M.gguf", False),
    ],
)
def test_server_gguf_family_mismatch_warns(tmp_path, capsys, model, gguf, warns):
    out = tmp_path / "r"
    meta = run_trials(
        harness=STUB_GOOD,
        goals=["g1"],
        trials=1,
        out=out,
        model=model,
        server_info={"gguf": gguf},
    )
    mismatch = [w for w in meta["warnings"] if "server" in w and "GGUF" in w]
    assert bool(mismatch) is warns
    assert (bool(mismatch) and mismatch[0] in capsys.readouterr().err) or not warns
    saved = json.loads((out / "meta.json").read_text())
    assert saved["warnings"] == meta["warnings"]


# M3: a claude_cli model is always a plumbing run.
def test_claude_cli_model_is_forced_to_plumbing(tmp_path):
    cfg = _write_config(tmp_path, MODELS_CLAUDE)
    out = tmp_path / "r"
    run_trials(
        harness=STUB_GOOD,
        goals=["g1"],
        trials=1,
        out=out,
        model="cc",
        plumbing=False,
        harness_config=cfg,
    )
    assert json.loads((out / "meta.json").read_text())["plumbing"] is True
    (row,) = load_results(out)
    assert row["plumbing"] is True
    assert "plumbing check" in summary_text([out])


def test_non_claude_model_is_not_forced_to_plumbing(tmp_path):
    cfg = _write_config(tmp_path, MODELS_OPENAI)
    out = tmp_path / "r"
    run_trials(
        harness=STUB_GOOD,
        goals=["g1"],
        trials=1,
        out=out,
        model="m",
        plumbing=False,
        harness_config=cfg,
    )
    assert json.loads((out / "meta.json").read_text())["plumbing"] is False


# M4: no silent stub model, and an exit-2 trial aborts the run.
def test_labmate_preset_requires_a_model(tmp_path, monkeypatch):
    fake = tmp_path / "labmate-fake"
    fake.write_text("#!/bin/sh\nexit 0\n")
    monkeypatch.setattr(runner, "LABMATE_BIN", fake)
    with pytest.raises(ValueError, match="--model is required"):
        run_trials(harness="labmate", goals=["g1"], trials=1, out=tmp_path / "r")
    assert not (tmp_path / "r").exists()


def test_exit_2_aborts_the_run_and_shows_the_stderr_tail(tmp_path):
    out = tmp_path / "r"
    with pytest.raises(ValueError, match="unknown model") as exc:
        run_trials(harness=STUB_EXIT2, goals=["g1", "g3"], trials=3, out=out)
    assert "exit 2" in str(exc.value)
    rows = load_results(out)
    assert len(rows) == 1 and rows[0]["exit"] == 2
    meta = json.loads((out / "meta.json").read_text())
    assert "exit 2" in meta["aborted"] and meta["end"] is not None


# M1: infrastructure errors stop a run early instead of burning all of it.
def test_three_consecutive_model_errors_stop_the_run(tmp_path, capsys):
    out = tmp_path / "r"
    run_trials(harness=STUB_MODEL_ERROR, goals=["g1", "g3"], trials=5, out=out)
    rows = load_results(out)
    assert len(rows) == 3 and all(r["status"] == "model_error" for r in rows)
    err = capsys.readouterr().err
    assert "3 consecutive" in err and "model_error" in err
    meta = json.loads((out / "meta.json").read_text())
    assert "3 consecutive" in meta["aborted"] and meta["end"] is not None


def test_a_good_trial_resets_the_model_error_streak(tmp_path, monkeypatch):
    statuses = iter(["model_error", "model_error", "done", "model_error", "model_error", "done"])
    real = runner._run_trial

    def fake(*args, **kwargs):
        row = real(*args, **kwargs)
        row["status"] = next(statuses)
        return row

    monkeypatch.setattr(runner, "_run_trial", fake)
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=6, out=out)
    assert len(load_results(out)) == 6


def test_a_context_overflow_does_not_count_toward_the_model_error_streak(tmp_path, monkeypatch):
    plan = iter(
        [
            ("model_error", "connection refused"),
            ("model_error", "connection refused"),
            ("model_error", "request (9000 tokens) exceeds the available context size (8192)"),
            ("model_error", "connection refused"),
            ("done", ""),
        ]
    )
    real = runner._run_trial

    def fake(*args, **kwargs):
        row = real(*args, **kwargs)
        row["status"], answer = next(plan)
        row["harness"] = {"answer": answer}
        return row

    monkeypatch.setattr(runner, "_run_trial", fake)
    out = tmp_path / "r"
    meta = run_trials(harness=STUB_GOOD, goals=["g1"], trials=5, out=out)
    rows = load_results(out)
    assert len(rows) == 5 and not meta.get("aborted")
    assert rows[2]["status"] == "model_error"


@pytest.mark.parametrize("phrase", ["Context Length", "context size", "exceed_context_size_error"])
def test_context_overflow_phrases(phrase):
    assert runner._is_context_overflow({"status": "model_error", "harness": {"answer": phrase}})
    assert not runner._is_context_overflow({"status": "done", "harness": {"answer": phrase}})
    assert not runner._is_context_overflow({"status": "model_error", "harness": None})


# S2: --set guard arms, honest aborted headers.
FAKE_ARGV_ECHO = (
    "#!{py}\nimport json, sys\n"
    "print(json.dumps({{'status': 'done', 'answer': '', 'argv': sys.argv[1:]}}))\n"
)


def _fake_labmate(tmp_path, monkeypatch):
    fake = tmp_path / "labmate-fake"
    fake.write_text(FAKE_ARGV_ECHO.format(py=sys.executable))
    fake.chmod(0o755)
    monkeypatch.setattr(runner, "LABMATE_BIN", fake)
    monkeypatch.setattr(
        runner,
        "binary_info",
        lambda b, c: {"path": str(b), "sha256": "abc", "mtime": 1, "newer_sources": []},
    )


def test_sets_are_passed_to_labmate_and_recorded(tmp_path, monkeypatch):
    _fake_labmate(tmp_path, monkeypatch)
    out = tmp_path / "r"
    sets = ["guards.enabled=false", "guards.citation_prompt=false"]
    run_trials(
        harness="labmate",
        goals=["g1"],
        trials=1,
        out=out,
        model="m",
        harness_config=_write_config(tmp_path, MODELS_OPENAI),
        plumbing=True,
        sets=sets,
    )
    argv = load_results(out)[0]["harness"]["argv"]
    pairs = [argv[i + 1] for i, a in enumerate(argv) if a == "--set"]
    assert pairs == sets
    assert json.loads((out / "meta.json").read_text())["sets"] == sets


def test_set_with_non_labmate_harness_is_usage_error(tmp_path):
    out = tmp_path / "r"
    with pytest.raises(ValueError, match="--set"):
        run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, sets=["a.b=c"])
    assert not out.exists()
    from run import main

    code = main(
        ["run", "--harness", "stub", "--goals", "g1", "--out", str(tmp_path / "r2"), "--set", "a=b"]
    )
    assert code == 2


def test_run_exits_nonzero_when_aborted(tmp_path, capsys):
    from run import main

    code = main(
        ["run", "--harness", STUB_MODEL_ERROR, "--goals", "g1", "--out", str(tmp_path / "r")]
    )
    assert code == 1
    assert "ABORTED:" in capsys.readouterr().out
    ok = main(
        [
            "run",
            "--harness",
            STUB_GOOD,
            "--goals",
            "g3",
            "--trials",
            "1",
            "--out",
            str(tmp_path / "ok"),
        ]
    )
    assert ok == 0


def test_keyboard_interrupt_marks_the_run_interrupted(tmp_path, monkeypatch):
    def boom(*args, **kwargs):
        raise KeyboardInterrupt

    monkeypatch.setattr(runner, "_run_trial", boom)
    out = tmp_path / "r"
    with pytest.raises(KeyboardInterrupt):
        run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    assert json.loads((out / "meta.json").read_text())["aborted"] == "interrupted"


def _events_db(path: Path, results: list[tuple[str, bool]]) -> None:
    """Write an events.db with one tool_result per (tool name, backend_failure) pair."""
    path.parent.mkdir(parents=True, exist_ok=True)
    conn = sqlite3.connect(path)
    conn.execute("CREATE TABLE events(seq INTEGER PRIMARY KEY, kind TEXT, payload TEXT)")
    for i, (name, failed) in enumerate(results):
        payload = {
            "name": name,
            "is_error": failed,
            "content": "x",
            "meta": {"backend_failure": failed},
        }
        conn.execute("INSERT INTO events VALUES (?, 'tool_result', ?)", (i, json.dumps(payload)))
    conn.commit()
    conn.close()


def test_search_down_trial_is_skipped_and_not_counted(tmp_path, monkeypatch):
    monkeypatch.setattr(
        runner,
        "canary",
        lambda url: {"ok": False, "attempts": 3, "results": 0, "error": "no results"},
    )
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=2, out=out, searxng_url="http://x")
    rows = load_results(out)
    assert len(rows) == 2
    for row in rows:
        assert row["status"] == "search_down"
        assert row["check"] == {"pass": False, "skipped": "search down"}
        assert row["judge"] is None
        assert row["canary"]["ok"] is False
        assert row["harness"] is None
        # the stub harness was never started
        assert not (trial_dir(out, "g2", row["trial"]) / "stub_argv.json").exists()
    text = summary_text([out])
    line = next(ln for ln in text.splitlines() if ln.startswith("g2"))
    assert line.split()[1] == "0/0"


def test_search_failures_are_counted_from_events(tmp_path, monkeypatch):
    monkeypatch.setattr(
        runner, "canary", lambda url: {"ok": True, "attempts": 1, "results": 3, "error": None}
    )
    real_popen = subprocess.Popen

    def popen(argv, **kw):
        if "--store" not in argv:  # not the trial: pass through (e.g. git)
            return real_popen(argv, **kw)
        store = Path(argv[argv.index("--store") + 1])
        _events_db(
            store,
            [
                ("web_search", False),
                ("web_search", True),
                ("read_file", True),
                ("web_search", True),
            ],
        )
        return real_popen(argv, **kw)

    monkeypatch.setattr(runner.subprocess, "Popen", popen)
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=out, searxng_url="http://x")
    (row,) = load_results(out)
    assert row["searches"] == 3 and row["search_failures"] == 2
    assert row["canary"]["ok"] is True
    assert row["status"] == "done"


def test_search_counts_are_zero_without_events_db(tmp_path, monkeypatch):
    monkeypatch.setattr(
        runner, "canary", lambda url: {"ok": True, "attempts": 1, "results": 1, "error": None}
    )
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=out, searxng_url="http://x")
    (row,) = load_results(out)
    assert row["searches"] == 0 and row["search_failures"] == 0


def test_goals_without_searxng_skip_the_canary(tmp_path, monkeypatch):
    def boom(url):
        raise AssertionError("canary must not run")

    monkeypatch.setattr(runner, "canary", boom)
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out, searxng_url="http://x")
    (row,) = load_results(out)
    assert "canary" not in row and "searches" not in row


def test_no_canary_for_a_custom_harness_without_searxng_url(tmp_path, monkeypatch):
    monkeypatch.setattr(runner, "canary", lambda url: pytest.fail("canary must not run"))
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=out)
    (row,) = load_results(out)
    assert row["status"] == "done" and row["canary"] is None


def _run_with_store(tmp_path, monkeypatch, make_store):
    monkeypatch.setattr(
        runner, "canary", lambda url: {"ok": True, "attempts": 1, "results": 1, "error": None}
    )
    real_popen = subprocess.Popen

    def popen(argv, **kw):
        if "--store" in argv:
            make_store(Path(argv[argv.index("--store") + 1]))
        return real_popen(argv, **kw)

    monkeypatch.setattr(runner.subprocess, "Popen", popen)
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=out, searxng_url="http://x")
    (row,) = load_results(out)
    return out, row


def test_corrupt_events_db_gives_unknown_counts_not_zero(tmp_path, monkeypatch):
    def garbage(store):
        store.parent.mkdir(parents=True, exist_ok=True)
        store.write_bytes(b"this is not a sqlite database" * 100)

    out, row = _run_with_store(tmp_path, monkeypatch, garbage)
    assert row["searches"] is None and row["search_failures"] is None
    assert 0 < len(row["search_count_error"]) <= 200
    assert row["status"] == "done"
    assert "1 trial(s) had unreadable event logs; their search counts are unknown" in (
        summary_text([out])
    )


def test_invalid_json_payload_is_skipped_and_flagged(tmp_path, monkeypatch):
    def half_bad(store):
        _events_db(store, [("web_search", True)])
        conn = sqlite3.connect(store)
        conn.execute("INSERT INTO events VALUES (9, 'tool_result', '{\"name\": \"web_se')")
        conn.commit()
        conn.close()

    _, row = _run_with_store(tmp_path, monkeypatch, half_bad)
    assert row["searches"] == 1 and row["search_failures"] == 1
    assert "not valid JSON" in row["search_count_error"]


FAKE_ENV_ECHO = (
    "#!{py}\nimport json, os, sys\n"
    "keys = ['CARGO_TARGET_DIR', 'CARGO_BUILD_TARGET_DIR']\n"
    "print(json.dumps({{'status': 'done', 'answer': '', 'argv': sys.argv[1:],\n"
    "                  'env': {{k: os.environ.get(k) for k in keys}}}}))\n"
)


def _fake_labmate_env(tmp_path, monkeypatch):
    _fake_labmate(tmp_path, monkeypatch)
    (tmp_path / "labmate-fake").write_text(FAKE_ENV_ECHO.format(py=sys.executable))


def test_goal_sets_come_before_arm_sets(tmp_path, monkeypatch):
    _fake_labmate(tmp_path, monkeypatch)
    goals = load_goals()
    goals["g1"] = {**goals["g1"], "sets": ["max_iterations=150", "shell_timeout_s=600"]}
    monkeypatch.setattr(runner, "load_goals", lambda: goals)
    out = tmp_path / "r"
    arm = ["shell_timeout_s=30"]
    run_trials(
        harness="labmate",
        goals=["g1", "g3"],
        trials=1,
        out=out,
        model="m",
        harness_config=_write_config(tmp_path, MODELS_OPENAI),
        plumbing=True,
        sets=arm,
    )
    rows = {r["goal"]: r for r in load_results(out)}

    def pairs(row):
        argv = row["harness"]["argv"]
        return [argv[i + 1] for i, a in enumerate(argv) if a == "--set"]

    assert pairs(rows["g1"]) == ["max_iterations=150", "shell_timeout_s=600", "shell_timeout_s=30"]
    assert rows["g1"]["goal_sets"] == ["max_iterations=150", "shell_timeout_s=600"]
    assert pairs(rows["g3"]) == arm and "goal_sets" not in rows["g3"]
    assert json.loads((out / "meta.json").read_text())["sets"] == arm


def test_goals_toml_gives_e1_its_own_limits():
    assert load_goals()["e1"]["sets"] == ["max_iterations=150", "shell_timeout_s=600"]


def test_e1_trial_runs_with_cargo_env(tmp_path, monkeypatch):
    from labbench import e1

    _fake_labmate_env(tmp_path, monkeypatch)
    base = tmp_path / "base"
    (base / "engine").mkdir(parents=True)
    (base / "engine" / "Cargo.toml").write_text("x")
    bench = tmp_path / "bench"
    bench.mkdir()
    (bench / "e1-base").symlink_to(base)
    monkeypatch.setenv("LABMATE_BENCH_DIR", str(bench))
    monkeypatch.setenv("CARGO_TARGET_DIR", "/shared/a")
    monkeypatch.setenv("CARGO_BUILD_TARGET_DIR", "/shared/b")
    monkeypatch.setattr(e1, "_run_tests", lambda ws: (False, ""))
    out = tmp_path / "r"
    run_trials(
        harness="labmate",
        goals=["e1", "g1"],
        trials=1,
        out=out,
        model="m",
        harness_config=_write_config(tmp_path, MODELS_OPENAI),
        plumbing=True,
    )
    rows = {r["goal"]: r for r in load_results(out)}
    assert rows["e1"]["harness"]["env"] == {
        "CARGO_TARGET_DIR": None,
        "CARGO_BUILD_TARGET_DIR": None,
    }
    assert rows["g1"]["harness"]["env"] == {
        "CARGO_TARGET_DIR": "/shared/a",
        "CARGO_BUILD_TARGET_DIR": "/shared/b",
    }


def test_meta_records_searxng_commit_and_canary(tmp_path, monkeypatch):
    calls = []

    def fake_canary(url):
        calls.append(url)
        return {"ok": True, "attempts": 1, "results": 4, "error": None}

    monkeypatch.setattr(runner, "canary", fake_canary)
    out = tmp_path / "r"
    run_trials(harness=STUB_GOOD, goals=["g1", "g2"], trials=1, out=out, searxng_url="http://x")
    meta = json.loads((out / "meta.json").read_text())
    lock = (runner.BENCH_DIR / "search" / "searxng.lock").read_text().strip()
    assert meta["searxng"] == {
        "commit": lock,
        "canary": {"ok": True, "attempts": 1, "results": 4, "error": None},
    }
    # one canary when the run opens, one before the g2 trial
    assert calls == ["http://x", "http://x"]


def test_meta_has_no_searxng_block_without_a_search_goal_or_url(tmp_path, monkeypatch):
    monkeypatch.setattr(runner, "canary", lambda url: pytest.fail("canary must not run"))
    no_goal = tmp_path / "a"
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=no_goal, searxng_url="http://x")
    assert "searxng" not in json.loads((no_goal / "meta.json").read_text())
    no_url = tmp_path / "b"
    run_trials(harness=STUB_GOOD, goals=["g2"], trials=1, out=no_url)
    assert "searxng" not in json.loads((no_url / "meta.json").read_text())


def test_labmate_open_run_takes_searxng_url_from_its_config_and_sets(tmp_path, monkeypatch):
    fake = tmp_path / "labmate-fake"
    fake.write_text("")
    monkeypatch.setattr(runner, "LABMATE_BIN", fake)
    monkeypatch.setattr(
        runner,
        "binary_info",
        lambda b, c: {"path": str(b), "sha256": "abc", "mtime": 1, "newer_sources": []},
    )
    canaried = []
    monkeypatch.setattr(
        runner, "canary", lambda url: canaried.append(url) or {"ok": True, "attempts": 1}
    )
    cfg = tmp_path / "cfg"
    cfg.mkdir()
    (cfg / "harness.toml").write_text('searxng_url = "http://127.0.0.1:8899"\n')
    (cfg / "models.toml").write_text('[m]\nprovider = "openai"\nbase_url = "http://x/v1"\n')

    run = runner.open_run("labmate", ["g2"], tmp_path / "a", model="m", harness_config=cfg)
    assert run.searxng_url == "http://127.0.0.1:8899"

    sets = ['searxng_url="http://127.0.0.1:7777"']
    run = runner.open_run(
        "labmate", ["g2"], tmp_path / "b", model="m", harness_config=cfg, sets=sets
    )
    assert run.searxng_url == "http://127.0.0.1:7777"
    assert canaried == ["http://127.0.0.1:8899", "http://127.0.0.1:7777"]


def _cargo_build(folder: Path) -> None:
    """A Cargo build folder: a `target` that directly holds CACHEDIR.TAG, and some build output."""
    folder.mkdir(parents=True)
    (folder / "CACHEDIR.TAG").write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
    (folder / "debug.bin").write_text("x")


def test_drop_builds_deletes_marked_targets_and_keeps_source(tmp_path):
    ws = tmp_path / "ws"
    _cargo_build(ws / "engine" / "target")
    _cargo_build(ws / "target")
    (ws / "engine" / "src.rs").write_text("fn main() {}")
    (ws / "README.md").write_text("hi")
    runner.drop_builds(ws)
    assert not (ws / "engine" / "target").exists()
    assert not (ws / "target").exists()
    assert (ws / "engine" / "src.rs").read_text() == "fn main() {}"
    assert (ws / "README.md").exists()


def test_drop_builds_keeps_a_target_without_cachedir_tag(tmp_path):
    ws = tmp_path / "ws"
    (ws / "engine" / "target").mkdir(parents=True)
    (ws / "engine" / "target" / "notes.txt").write_text("the agent's work")
    runner.drop_builds(ws)
    assert (ws / "engine" / "target" / "notes.txt").read_text() == "the agent's work"


def test_drop_builds_never_follows_or_deletes_a_symlink(tmp_path):
    ws = tmp_path / "ws"
    ws.mkdir()
    outside = tmp_path / "outside"
    _cargo_build(outside)
    (ws / "target").symlink_to(outside, target_is_directory=True)
    runner.drop_builds(ws)
    assert (ws / "target").is_symlink()
    assert (outside / "CACHEDIR.TAG").exists()
    assert (outside / "debug.bin").exists()


def test_drop_builds_reports_a_folder_it_cannot_delete_and_does_not_raise(
    tmp_path, monkeypatch, capsys
):
    ws = tmp_path / "ws"
    stuck = ws / "engine" / "target"
    _cargo_build(stuck)

    def refuse(path, *args, **kwargs):
        raise PermissionError(13, "Permission denied")

    monkeypatch.setattr(runner.shutil, "rmtree", refuse)
    runner.drop_builds(ws)
    err = capsys.readouterr().err
    assert str(stuck) in err
    assert "Permission denied" in err
    assert err.count("\n") == 1


def test_drop_builds_on_a_missing_ws_is_silent(tmp_path, capsys):
    runner.drop_builds(tmp_path / "nowhere")
    captured = capsys.readouterr()
    assert captured.out == "" and captured.err == ""


def test_build_is_present_while_graded_and_gone_after_run_one(tmp_path, monkeypatch):
    out = tmp_path / "r"
    real_check = runner.check
    seen = {}

    def graded(goal, ws, answer):
        _cargo_build(ws / "engine" / "target")
        result = real_check(goal, ws, answer)
        seen["during"] = (ws / "engine" / "target" / "CACHEDIR.TAG").exists()
        return result

    monkeypatch.setattr(runner, "check", graded)
    run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    ws = trial_dir(out, "g1", 1) / "ws"
    assert seen["during"] is True
    assert not (ws / "engine" / "target").exists()
    assert len(load_results(out)) == 1


def test_build_is_deleted_when_the_trial_is_interrupted(tmp_path, monkeypatch):
    out = tmp_path / "r"

    def interrupted(*args, **kwargs):
        ws = trial_dir(out, "g1", 1) / "ws"
        _cargo_build(ws / "engine" / "target")
        raise KeyboardInterrupt

    monkeypatch.setattr(runner, "_run_trial", interrupted)
    with pytest.raises(KeyboardInterrupt):
        run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    assert not (trial_dir(out, "g1", 1) / "ws" / "engine" / "target").exists()


def test_ctrl_c_during_the_delete_keeps_the_graded_row(tmp_path, monkeypatch):
    out = tmp_path / "r"

    def interrupted(ws):
        raise KeyboardInterrupt

    monkeypatch.setattr(runner, "drop_builds", interrupted)
    with pytest.raises(KeyboardInterrupt):
        run_trials(harness=STUB_GOOD, goals=["g1"], trials=1, out=out)
    assert len(load_results(out)) == 1


def test_drop_builds_leaves_a_workspace_that_is_a_link_alone(tmp_path):
    real = tmp_path / "real"
    _cargo_build(real / "target")
    ws = tmp_path / "ws"
    ws.symlink_to(real, target_is_directory=True)
    runner.drop_builds(ws)
    assert (real / "target" / "CACHEDIR.TAG").exists()


def test_drop_builds_leaves_a_trial_folder_that_is_a_link_alone(tmp_path):
    real = tmp_path / "real"
    _cargo_build(real / "ws" / "engine" / "target")
    trial = tmp_path / "trial"
    trial.symlink_to(real, target_is_directory=True)
    runner.drop_builds(trial / "ws")
    assert (real / "ws" / "engine" / "target" / "CACHEDIR.TAG").exists()


def test_drop_builds_does_not_follow_a_link_inside_ws(tmp_path):
    outside = tmp_path / "elsewhere"
    _cargo_build(outside / "target")
    ws = tmp_path / "ws"
    ws.mkdir()
    (ws / "engine").symlink_to(outside, target_is_directory=True)
    runner.drop_builds(ws)
    assert (outside / "target" / "CACHEDIR.TAG").exists()


def test_drop_builds_keeps_a_marked_folder_with_another_name(tmp_path):
    ws = tmp_path / "ws"
    _cargo_build(ws / ".cache")
    runner.drop_builds(ws)
    assert (ws / ".cache" / "CACHEDIR.TAG").exists()


def test_drop_builds_reports_an_unreadable_folder_and_does_not_raise(tmp_path, capsys):
    ws = tmp_path / "ws"
    locked = ws / "locked"
    locked.mkdir(parents=True)
    locked.chmod(0o000)
    try:
        runner.drop_builds(ws)
    finally:
        locked.chmod(0o755)
    err = capsys.readouterr().err
    assert str(locked) in err
    assert err.count("\n") == 1
