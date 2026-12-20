"""Run benchmark trials: a fresh workspace and one harness subprocess per trial, then a check."""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import os
import re
import shlex
import shutil
import signal
import sqlite3
import subprocess
import sys
import time
import tomllib
from dataclasses import dataclass
from pathlib import Path

from labbench import e1
from labbench.checks import check
from labbench.fixtures import reset
from labbench.search import canary
from labbench.search import searxng_url as _configured_searxng_url

BENCH_DIR = Path(__file__).resolve().parents[1]
HARNESS_DIR = Path(__file__).resolve().parents[2]
SEARXNG_LOCK = BENCH_DIR / "search" / "searxng.lock"
GOALS_PATH = Path(__file__).with_name("goals.toml")
STUB_PATH = BENCH_DIR / "stub" / "stub_harness.py"
GRACE_S = 5.0
LABMATE_BIN = HARNESS_DIR / "target" / "release" / "labmate"
DEFAULT_HARNESS_CONFIG = HARNESS_DIR / "config"
DEADLINE_MARGIN_S = 20
MIN_DEADLINE_S = 30
MAX_CONSECUTIVE_MODEL_ERRORS = 3
CRATES_DIR = HARNESS_DIR / "crates"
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


def _is_cargo_build(path: Path) -> bool:
    """A real `target` folder that directly holds a regular file CACHEDIR.TAG (Cargo's marker)."""
    try:
        if path.is_symlink() or not path.is_dir():
            return False
        tag = path / "CACHEDIR.TAG"
        return tag.is_file() and not tag.is_symlink()
    except OSError:
        return False


def drop_builds(ws: Path) -> None:
    """Delete every Cargo build folder under `ws`. Symlinks are never followed or deleted, and a
    deleted build is not walked into. Never raises for a file-system error: a folder that can't be
    deleted gets one line on stderr."""
    try:
        if ws.is_symlink() or ws.parent.is_symlink() or not ws.is_dir():
            return
    except OSError:
        return

    def report(err: OSError) -> None:
        print(f"could not read {err.filename or ws}: {err}", file=sys.stderr)

    for root, dirs, _files in os.walk(ws, onerror=report):
        for name in list(dirs):
            path = Path(root, name)
            if name != "target" or not _is_cargo_build(path):
                continue
            dirs.remove(name)
            try:
                shutil.rmtree(path)
            except OSError as exc:
                print(f"could not delete build {path}: {exc}", file=sys.stderr)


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


def _kill_and_release(proc: subprocess.Popen) -> None:
    """Kill the group after an unexpected exception, then reap the leader and close its pipes."""
    _kill_group(proc)
    try:
        proc.wait(timeout=GRACE_S)
    except subprocess.TimeoutExpired:
        pass
    for pipe in (proc.stdin, proc.stdout, proc.stderr):
        if pipe is not None:
            pipe.close()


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


def git_state(harness_dir: Path) -> dict:
    """Commit that last touched `harness_dir`, plus `git status --porcelain` for it.

    Without git (or outside a repo) the commit is None and the tree counts as dirty: a run
    whose code state is unknown must not look clean.
    """

    def git(*args: str) -> str:
        return subprocess.run(
            ["git", "-C", str(harness_dir), *args],
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        ).stdout

    try:
        commit = git("log", "-1", "--format=%H", "--", ".").strip() or None
        status = git("status", "--porcelain", "--", ".").rstrip("\n")
    except (OSError, subprocess.SubprocessError):
        return {"commit": None, "status": None, "dirty": True}
    return {"commit": commit, "status": status, "dirty": bool(status)}


def binary_info(binary: Path, crates_dir: Path) -> dict:
    """sha256 and mtime of the harness binary, and any crate source newer than it."""
    binary = Path(binary)
    mtime = binary.stat().st_mtime
    newer = sorted(str(p) for p in Path(crates_dir).rglob("*.rs") if p.stat().st_mtime > mtime)
    return {
        "path": str(binary),
        "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "mtime": mtime,
        "newer_sources": newer,
    }


def _model_provider(config_dir: Path | None, model: str) -> str | None:
    """The `provider` of `model` in `<config_dir>/models.toml`, or None if it cannot be read."""
    if config_dir is None:
        return None
    try:
        data = tomllib.loads((Path(config_dir) / "models.toml").read_text())
    except (OSError, tomllib.TOMLDecodeError):
        return None
    entry = data.get(model)
    return entry.get("provider") if isinstance(entry, dict) else None


def _search_counts(store: Path) -> dict:
    """`web_search` results in a trial's events.db, and how many had `meta.backend_failure`.

    A db that cannot be read at all (a stale WAL or a mid-write kill after a timeout) gives None
    counts plus `search_count_error`, never 0: unknown must not read as "no failures". A payload
    that is not valid JSON is skipped, and the row still gets `search_count_error`.
    """
    searches = failures = bad = 0
    if Path(store).is_file():
        try:
            conn = sqlite3.connect(f"file:{store}?mode=ro", uri=True)
            try:
                rows = conn.execute("SELECT payload FROM events WHERE kind = 'tool_result'")
                for (payload,) in rows:
                    try:
                        event = json.loads(payload)
                        name = event.get("name")
                        failed = (event.get("meta") or {}).get("backend_failure")
                    except (TypeError, ValueError, AttributeError):
                        bad += 1
                        continue
                    if name == "web_search":
                        searches += 1
                        failures += bool(failed)
            finally:
                conn.close()
        except sqlite3.Error as e:
            if "no such table" not in str(e):  # a store with no events (the stub's) counts as 0
                error = f"{type(e).__name__}: {e}"[:200]
                return {"searches": None, "search_failures": None, "search_count_error": error}
    counts = {"searches": searches, "search_failures": failures}
    if bad:
        counts["search_count_error"] = (
            f"{bad} event payload(s) were not valid JSON and were skipped"
        )
    return counts


class RunAborted(ValueError):
    """The run stopped on a trial that exited 2; the run directory keeps what was recorded."""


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
    searxng: str | None = None,
    goal_sets: list[str] | None = None,
) -> dict:
    tdir = trial_dir(out, goal, trial)
    ws = tdir / "ws"
    store = tdir / "events.db"
    needs_search = "searxng" in goal_cfg.get("needs", [])
    health = None
    if needs_search and searxng:
        health = canary(searxng)
        if not health["ok"]:
            return {
                "run_id": run_id,
                "model": model,
                "goal": goal,
                "trial": trial,
                "exit": None,
                "status": "search_down",
                "elapsed_s": 0.0,
                "timed_out": False,
                "harness": None,
                "check": {"pass": False, "skipped": "search down"},
                "judge": None,
                "plumbing": plumbing,
                "canary": health,
            }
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
        "--deadline-s",
        str(max(MIN_DEADLINE_S, int(cap_s) - DEADLINE_MARGIN_S)),
        "--json",
        *[arg for item in goal_sets or [] for arg in ("--set", item)],
        *extra_args,
    ]

    t0 = time.monotonic()
    proc = subprocess.Popen(
        argv,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        start_new_session=True,
        env=e1.cargo_env() if goal == "e1" else None,
    )
    timed_out = False
    try:
        try:
            stdout, stderr = proc.communicate(timeout=cap_s)
        except subprocess.TimeoutExpired:
            timed_out = True
            _kill_group(proc)
            stdout, stderr = proc.communicate()
    except BaseException:
        # Ctrl-C or any other failure: the trial runs in its own session, so it would be orphaned.
        _kill_and_release(proc)
        raise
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

    row = {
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
    if goal_sets:
        row["goal_sets"] = list(goal_sets)
    if needs_search:
        row["canary"] = health
        row.update(_search_counts(store))
    return row


@dataclass
class Run:
    """An open run directory: what `run_one` needs for each trial, and the meta `close_run` saves."""

    out: Path
    cfg: dict[str, dict]
    harness_cmd: str
    extra_args: list[str]
    model: str
    plumbing: bool
    run_id: str
    searxng_url: str | None
    meta: dict

    def save_meta(self) -> None:
        (self.out / "meta.json").write_text(json.dumps(self.meta, indent=2))


def validate_run(
    harness: str,
    goals: list[str],
    out: Path,
    model: str | None,
    sets: list[str],
    harness_config: Path | None,
) -> None:
    """Raise ValueError for anything that would make `open_run` fail; touches nothing on disk."""
    cfg = load_goals()
    for goal in goals:
        if goal not in cfg:
            raise ValueError(f"unknown goal: {goal!r}")
    if out.is_file():
        raise ValueError(f"--out names an existing file, not a directory: {out}")
    if out.exists() and any(out.iterdir()):
        raise ValueError(f"refusing to reuse non-empty run directory: {out}")
    if harness == "labmate" and not model:
        raise ValueError(
            "--model is required with --harness labmate (a model name from models.toml)"
        )
    if sets and harness != "labmate":
        raise ValueError("--set only works with --harness labmate")
    for item in sets:
        if "=" not in item or item.startswith("="):
            raise ValueError(f"--set needs KEY=VALUE, got {item!r}")
    resolve_harness(harness, harness_config)


def open_run(
    harness: str,
    goals: list[str],
    out: Path,
    model: str | None = None,
    plumbing: bool = False,
    server_info: dict | None = None,
    price_per_hour: float | None = None,
    harness_config: Path | None = None,
    sets: list[str] | None = None,
    searxng_url: str | None = None,
    extra_meta: dict | None = None,
) -> Run:
    """Validate, then create the run directory with its config copy, meta.json and results.jsonl.

    `out` is made absolute first: goal prompts embed workspace paths, and the agent's file tools
    resolve a relative path against the workspace. Refuses an `out` that is a file or a non-empty
    directory. The run directory records what was measured: a copy of the harness config, the git
    state, and (for the labmate preset) the binary. `sets` are `KEY=VALUE` config overrides passed
    to every labmate trial as `--set`. `extra_meta` is merged into meta.json.
    """
    out = Path(out).resolve()
    sets = list(sets or [])
    validate_run(harness, goals, out, model, sets, harness_config)
    cfg = load_goals()
    model = model or "stub"
    harness_cmd, extra_args = resolve_harness(harness, harness_config)
    for item in sets:
        extra_args += ["--set", item]
    config_dir = (
        Path(harness_config)
        if harness_config
        else (DEFAULT_HARNESS_CONFIG if harness == "labmate" else None)
    )
    if searxng_url is None and harness == "labmate" and config_dir is not None:
        searxng_url = _configured_searxng_url(config_dir, sets)
    warnings: list[str] = []
    if _model_provider(config_dir, model) == "claude_cli":
        plumbing = True  # a Claude-backed run is never a benchmark result
    binary = None
    if harness == "labmate":
        binary = binary_info(LABMATE_BIN, CRATES_DIR)
        if binary["newer_sources"]:
            names = ", ".join(Path(p).name for p in binary["newer_sources"][:5])
            warnings.append(
                f"{len(binary['newer_sources'])} harness source file(s) are newer than the "
                f"binary ({names}); rebuild with cargo build --release before trusting this run"
            )
    family = re.match(r"[a-z]+", model.lower())
    gguf = str((server_info or {}).get("gguf", ""))
    if server_info and family and family.group() not in gguf.lower():
        warnings.append(
            f"the server is running {gguf or 'an unknown GGUF'}, which does not look like "
            f"{model} (family {family.group()!r}); restart the server on the right GGUF and "
            "copy server-info.json back before trusting this run"
        )
    out.mkdir(parents=True, exist_ok=True)
    if config_dir is not None and Path(config_dir).is_dir():
        shutil.copytree(config_dir, out / "config")
    git = git_state(HARNESS_DIR)
    if git["dirty"]:
        warnings.append("the harness working tree has uncommitted changes (see git_status)")
    for w in warnings:
        print(f"warning: {w}", file=sys.stderr)
    run_id = out.name
    meta = {
        "run_id": run_id,
        "harness": harness,
        "harness_command": harness_cmd,
        "model": model,
        "plumbing": plumbing,
        "server_info": server_info,
        "price_per_hour": price_per_hour,
        "harness_commit": git["commit"],
        "dirty": git["dirty"],
        "git_status": git["status"],
        "binary": binary,
        "sets": sets,
        "warnings": warnings,
        "aborted": None,
        "start": dt.datetime.now(dt.UTC).isoformat(),
        "end": None,
        **(extra_meta or {}),
    }
    if searxng_url and any("searxng" in cfg[g].get("needs", []) for g in goals):
        lock = SEARXNG_LOCK.read_text().strip() if SEARXNG_LOCK.is_file() else None
        meta["searxng"] = {"commit": lock, "canary": canary(searxng_url)}
    run = Run(out, cfg, harness_cmd, extra_args, model, plumbing, run_id, searxng_url, meta)
    run.save_meta()
    write_results(out, [])
    return run


def close_run(run: Run, aborted: str | None = None) -> None:
    """Record the end time (and, if given, the reason the run stopped early) in meta.json."""
    if aborted is not None:
        run.meta["aborted"] = aborted
    run.meta["end"] = dt.datetime.now(dt.UTC).isoformat()
    run.save_meta()


def streak_message(streak: int) -> str:
    return (
        f"stopping: {streak} consecutive trials ended model_error (the model "
        "server or tunnel is probably down); fix it and rerun"
    )


def run_one(run: Run, goal: str, trial: int, cap_s: float, streak: int = 0) -> tuple[dict, int]:
    """Run one trial of `goal`, append its row to results.jsonl, and return (row, new streak).

    `streak` counts consecutive model_error trials so far (context overflows and `search_down`
    rows do not count). A trial that exits 2 records `aborted` in this run's meta and raises
    RunAborted; the caller decides what the streak means.
    """
    try:
        row = _run_trial(
            run.harness_cmd,
            run.extra_args,
            goal,
            run.cfg[goal],
            trial,
            run.out,
            model=run.model,
            cap_s=cap_s,
            plumbing=run.plumbing,
            run_id=run.run_id,
            searxng=run.searxng_url,
            goal_sets=run.cfg[goal].get("sets", []) if run.meta["harness"] == "labmate" else [],
        )
        # The row is saved before the delete, so a slow or interrupted delete cannot lose it.
        with (run.out / "results.jsonl").open("a") as fh:
            fh.write(json.dumps(row) + "\n")
    finally:
        # After grading, also on a raise or Ctrl-C: the build is never needed again.
        drop_builds(trial_dir(run.out, goal, trial) / "ws")
    if row["status"] == "search_down":
        return row, streak
    if row["exit"] == 2:
        # Exit 2 is a usage or config error (bad model name, unknown tool): every later trial
        # would fail the same way.
        tail = _stderr_tail(trial_dir(run.out, goal, trial))
        run.meta["aborted"] = f"{goal} trial {trial} exit 2: {tail}"
        raise RunAborted(
            f"{goal} trial {trial} exit 2 (usage or config error); run aborted. "
            f"stderr tail:\n{tail}"
        )
    if row["status"] == "model_error" and not _is_context_overflow(row):
        return row, streak + 1
    return row, 0


def e1_available(goal: str) -> bool:
    """False (with a message) for e1 when its base copy is missing."""
    if goal == "e1" and not e1.base_dir().is_dir():
        print(E1_MISSING_MSG.format(path=e1.base_dir()), file=sys.stderr)
        return False
    return True


def run_trials(
    harness: str,
    goals: list[str],
    trials: int | None,
    out: Path,
    model: str | None = None,
    plumbing: bool = False,
    server_info: dict | None = None,
    cap_s: float | None = None,
    price_per_hour: float | None = None,
    harness_config: Path | None = None,
    sets: list[str] | None = None,
    searxng_url: str | None = None,
) -> dict:
    """Run trials of each goal and return the run's meta (its `aborted` says why it stopped early).

    `trials` (None = each goal's goals.toml default) and `cap_s` (None = each goal's cap)
    override the defaults; see `open_run` for how the run directory is made.
    Before each trial of a goal that needs searxng, a canary query checks search is up; when it
    is not, the trial is skipped (status `search_down`). `searxng_url` names that server; None
    means the labmate preset's configured one, and no canary for any other harness.
    """
    run = open_run(
        harness,
        goals,
        out,
        model=model,
        plumbing=plumbing,
        server_info=server_info,
        price_per_hour=price_per_hour,
        harness_config=harness_config,
        sets=sets,
        searxng_url=searxng_url,
    )
    streak = 0  # consecutive model_error trials
    aborted = None
    try:
        for goal in goals:
            if not e1_available(goal):
                continue
            goal_cfg = run.cfg[goal]
            goal_cap = cap_s if cap_s is not None else goal_cfg["cap_s"]
            goal_trials = trials if trials is not None else goal_cfg["trials"]
            for trial in range(1, goal_trials + 1):
                _, streak = run_one(run, goal, trial, goal_cap, streak)
                if streak >= MAX_CONSECUTIVE_MODEL_ERRORS:
                    aborted = streak_message(streak)
                    print(aborted, file=sys.stderr)
                    return run.meta
    except KeyboardInterrupt:
        aborted = "interrupted"
        raise
    finally:
        close_run(run, aborted)
    return run.meta


CONTEXT_OVERFLOW_MARKERS = ("context size", "context length", "exceed_context")


def _is_context_overflow(row: dict) -> bool:
    """A model_error trial that overflowed the context: the goal's fault, not a down server.

    It is still recorded as model_error, but it must not count toward the abort streak.
    """
    if row.get("status") != "model_error":
        return False
    answer = str((row.get("harness") or {}).get("answer", "")).lower()
    return any(marker in answer for marker in CONTEXT_OVERFLOW_MARKERS)


def _stderr_tail(tdir: Path, lines: int = 10) -> str:
    path = tdir / "stderr.log"
    text = path.read_text() if path.exists() else ""
    return "\n".join(text.splitlines()[-lines:])
