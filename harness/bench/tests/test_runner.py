"""Trial runner: one harness subprocess per trial, fresh fixtures, timeout kills the group, judging."""

import json
import os
import shlex
import sys
import time
from pathlib import Path

from labbench import judge
from labbench.runner import load_results, run_trials, trial_dir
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
