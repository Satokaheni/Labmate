"""Run benchmark trials: a fresh workspace and one harness subprocess per trial, then a check."""

from __future__ import annotations

import datetime as dt
import json
import os
import shlex
import signal
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from labbench import e1
from labbench.checks import check
from labbench.fixtures import reset

BENCH_DIR = Path(__file__).resolve().parents[1]
HARNESS_DIR = Path(__file__).resolve().parents[2]
GOALS_PATH = Path(__file__).with_name("goals.toml")
STUB_PATH = BENCH_DIR / "stub" / "stub_harness.py"
GRACE_S = 5.0
LABMATE_BIN = HARNESS_DIR / "target" / "release" / "labmate"
DEFAULT_HARNESS_CONFIG = HARNESS_DIR / "config"
E1_MISSING_MSG = "skipping e1: base copy not found at {path}; run bench/e1/make_e1.py build"
PRESETS = {"stub": f"{shlex.quote(sys.executable)} {shlex.quote(str(STUB_PATH))} --mode good"}


def resolve_harness(harness: str, harness_config: Path | None) -> tuple[str, list[str]]:
    """Return (command prefix, extra args appended after `run`) for a preset name or command."""
    if harness == "labmate":
        if not LABMATE_BIN.is_file():
            raise ValueError(f"{LABMATE_BIN} not found: run cargo build --release in harness/")
        config = Path(harness_config) if harness_config else DEFAULT_HARNESS_CONFIG
        return shlex.quote(str(LABMATE_BIN)), ["--config", str(config)]
    return PRESETS.get(harness, harness), []


def load_goals() -> dict[str, dict]:
    return tomllib.loads(GOALS_PATH.read_text())["goals"]


def trial_dir(out: Path, goal: str, trial: int) -> Path:
    return Path(out) / "trials" / f"{goal}-t{trial}"


def render_prompt(template: str, ws: Path) -> str:
    """Substitute the literal {ws} placeholder. Other braces (e.g. LaTeX) are left alone."""
    return template.replace("{ws}", str(ws))


def load_results(out: Path) -> list[dict]:
    path = Path(out) / "results.jsonl"
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def write_results(out: Path, rows: list[dict]) -> None:
    text = "".join(json.dumps(row) + "\n" for row in rows)
    (Path(out) / "results.jsonl").write_text(text)


def _signal_group(pgid: int, sig: int) -> None:
    try:
        os.killpg(pgid, sig)
    except (ProcessLookupError, PermissionError):
        # PermissionError (EPERM) is what macOS returns while group members are still exiting.
        pass


def _group_alive(pgid: int) -> bool:
    try:
        os.killpg(pgid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True  # members are mid-exit; keep polling
    return True


def _kill_group(proc: subprocess.Popen, grace_s: float = GRACE_S) -> None:
    """SIGTERM the whole process group, wait up to grace_s, then SIGKILL whatever remains."""
    pgid = proc.pid
    _signal_group(pgid, signal.SIGTERM)
    deadline = time.monotonic() + grace_s
    while time.monotonic() < deadline:
        proc.poll()  # reap the leader so only live group members count
        if not _group_alive(pgid):
            return
        time.sleep(0.05)
    _signal_group(pgid, signal.SIGKILL)


def _parse_harness(stdout: str) -> dict | None:
    text = stdout.strip()
    if not text:
        return None
    for candidate in (text, text.splitlines()[-1]):
        try:
            value = json.loads(candidate)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict):
            return value
    return None


def _harness_commit() -> str | None:
    try:
        out = subprocess.run(
            ["git", "-C", str(HARNESS_DIR), "log", "-1", "--format=%H", "--", "."],
            capture_output=True,
            text=True,
            check=True,
            timeout=10,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    return out.stdout.strip() or None


def _run_trial(
    harness_cmd: str,
    extra_args: list[str],
    goal: str,
    goal_cfg: dict,
    trial: int,
    out: Path,
    *,
    model: str,
    cap_s: float,
    plumbing: bool,
    run_id: str,
) -> dict:
    tdir = trial_dir(out, goal, trial)
    ws = tdir / "ws"
    store = tdir / "events.db"
    if goal == "e1":
        e1.prepare(ws)
    else:
        reset(ws)
    prompt = render_prompt(goal_cfg["prompt"], ws)
    argv = shlex.split(harness_cmd) + [
        "run",
        prompt,
        "--workspace",
        str(ws),
        "--model",
        model,
        "--store",
        str(store),
        "--json",
        *extra_args,
    ]

    t0 = time.monotonic()
    proc = subprocess.Popen(
        argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True
    )
    timed_out = False
    try:
        stdout, stderr = proc.communicate(timeout=cap_s)
    except subprocess.TimeoutExpired:
        timed_out = True
        _kill_group(proc)
        stdout, stderr = proc.communicate()
    elapsed = round(time.monotonic() - t0, 3)

    (tdir / "stderr.log").write_text(stderr or "")
    harness = _parse_harness(stdout)
    answer = str(harness.get("answer", "")) if harness else ""
    (tdir / "answer.txt").write_text(answer)
    if timed_out:
        status = "timeout"
    elif harness:
        status = str(harness.get("status", "error"))
    else:
        status = "error"

    return {
        "run_id": run_id,
        "model": model,
        "goal": goal,
        "trial": trial,
        "exit": proc.returncode,
        "status": status,
        "elapsed_s": elapsed,
        "timed_out": timed_out,
        "harness": harness,
        "check": check(goal, ws, answer),
        "judge": "pending" if goal_cfg.get("judge") else None,
        "plumbing": plumbing,
    }


def run_trials(
    harness: str,
    goals: list[str],
    trials: int | None,
    out: Path,
    model: str = "stub",
    plumbing: bool = False,
    server_info: dict | None = None,
    cap_s: float | None = None,
    price_per_hour: float | None = None,
    harness_config: Path | None = None,
) -> None:
    """Run trials of each goal.

    `trials` (None = each goal's goals.toml default) and `cap_s` (None = each goal's cap)
    override the defaults. Refuses an `out` directory that exists and is non-empty.
    """
    out = Path(out)
    cfg = load_goals()
    for goal in goals:
        if goal not in cfg:
            raise ValueError(f"unknown goal: {goal!r}")
    if out.exists() and any(out.iterdir()):
        raise ValueError(f"refusing to reuse non-empty run directory: {out}")
    harness_cmd, extra_args = resolve_harness(harness, harness_config)
    out.mkdir(parents=True, exist_ok=True)
    run_id = out.name
    meta = {
        "run_id": run_id,
        "harness": harness,
        "harness_command": harness_cmd,
        "model": model,
        "plumbing": plumbing,
        "server_info": server_info,
        "price_per_hour": price_per_hour,
        "harness_commit": _harness_commit(),
        "start": dt.datetime.now(dt.UTC).isoformat(),
        "end": None,
    }
    (out / "meta.json").write_text(json.dumps(meta, indent=2))
    write_results(out, [])

    for goal in goals:
        goal_cfg = cfg[goal]
        if goal == "e1" and not e1.base_dir().is_dir():
            print(E1_MISSING_MSG.format(path=e1.base_dir()), file=sys.stderr)
            continue
        goal_cap = cap_s if cap_s is not None else goal_cfg["cap_s"]
        goal_trials = trials if trials is not None else goal_cfg["trials"]
        for trial in range(1, goal_trials + 1):
            row = _run_trial(
                harness_cmd,
                extra_args,
                goal,
                goal_cfg,
                trial,
                out,
                model=model,
                cap_s=goal_cap,
                plumbing=plumbing,
                run_id=run_id,
            )
            with (out / "results.jsonl").open("a") as fh:
                fh.write(json.dumps(row) + "\n")

    meta["end"] = dt.datetime.now(dt.UTC).isoformat()
    (out / "meta.json").write_text(json.dumps(meta, indent=2))
