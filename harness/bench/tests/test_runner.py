"""Trial runner: one harness subprocess per trial, fresh fixtures, timeout kills the group, judging."""

import json
import os
import shlex
import sys
import time
from pathlib import Path

import pytest

from labbench import judge
from labbench.runner import load_goals, load_results, render_prompt, run_trials, trial_dir
from labbench.stats import summary_text

STUB = Path(__file__).resolve().parents[1] / "stub" / "stub_harness.py"


def _stub(mode: str) -> str:
    return f"{shlex.quote(sys.executable)} {shlex.quote(str(STUB))} --mode {mode}"


STUB_GOOD = _stub("good")
STUB_IDLE = _stub("idle")
STUB_HANG = _stub("hang")
STUB_DIRTY = _stub("dirty")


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
