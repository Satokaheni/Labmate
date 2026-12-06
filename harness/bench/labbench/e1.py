"""Goal e1: re-implement a removed piece of the Rust engine, judged by the piece's own tests.

The base copy (engine without Game::seat_copy's body) lives under $LABMATE_BENCH_DIR, outside
every repo, and is built by bench/e1/make_e1.py.
"""

from __future__ import annotations

import filecmp
import os
import shutil
import subprocess
from pathlib import Path

TARGET = "engine/crates/core/src/copy.rs"
BRIEF = Path(__file__).resolve().parent.parent / "e1" / "brief.md"
TASK_FILE = "E1_TASK.md"
TEST_TIMEOUT_S = 1500
TAIL_LINES = 40
IGNORED_DIRS = {"target"}


def bench_dir() -> Path:
    return Path(os.environ.get("LABMATE_BENCH_DIR") or Path.home() / "Work" / "labmate-bench")


def base_dir() -> Path:
    return bench_dir() / "e1-base"


def cargo_env() -> dict[str, str]:
    """Cargo's environment. The target dir stays inside each copy (engine/target): a test binary
    bakes in CARGO_MANIFEST_DIR, which locates the card data, so a build cache shared between
    copies would read another copy's data folder."""
    env = dict(os.environ)
    env.pop("CARGO_TARGET_DIR", None)
    env.pop("CARGO_BUILD_TARGET_DIR", None)
    return env


def prepare(ws: Path) -> None:
    """Copy the base into the trial workspace and drop the task brief beside it."""
    ws = Path(ws)
    shutil.copytree(base_dir().resolve(), ws, dirs_exist_ok=True)
    shutil.copyfile(BRIEF, ws / TASK_FILE)


def _files(root: Path, top: str) -> set[str]:
    """Relative file paths under root/top, skipping build output."""
    found = set()
    for dirpath, dirnames, filenames in os.walk(root / top):
        dirnames[:] = [d for d in dirnames if d not in IGNORED_DIRS]
        for name in filenames:
            found.add(str((Path(dirpath) / name).relative_to(root)))
    return found


def changed_files(ws: Path) -> list[str]:
    """Files under the base's top-level folders that differ from, or are missing in, the base."""
    base = base_dir().resolve()
    changed = []
    for top in sorted(p.name for p in base.iterdir() if p.is_dir()):
        theirs, ours = _files(Path(ws), top), _files(base, top)
        for rel in sorted(theirs | ours):
            if rel not in theirs or rel not in ours:
                changed.append(rel)
            elif not filecmp.cmp(base / rel, Path(ws) / rel, shallow=False):
                changed.append(rel)
    return changed


def _run_tests(
    ws: Path, cmd: list[str] | None = None, timeout: float = TEST_TIMEOUT_S
) -> tuple[bool, str]:
    """Run the core tests in their own process group. Returns (passed, last lines of output)."""
    from labbench.runner import (
        _kill_and_release,
        _kill_group,
    )  # lazy: runner imports checks, which imports this

    cmd = cmd or ["cargo", "test", "-p", "optcg_core"]
    try:
        proc = subprocess.Popen(
            cmd,
            cwd=Path(ws) / "engine",
            env=cargo_env(),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            start_new_session=True,
        )
    except OSError as exc:
        return False, f"could not start {cmd[0]}: {exc!r}"
    try:
        try:
            out, _ = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            _kill_group(proc)
            out, _ = proc.communicate()
            return False, f"timed out after {timeout}s\n" + _tail(out)
    except BaseException:
        _kill_and_release(proc)  # Ctrl-C must not orphan cargo and its test binaries
        raise
    return proc.returncode == 0, _tail(out)


def _tail(text: str, n: int = TAIL_LINES) -> str:
    return "\n".join(text.splitlines()[-n:])


def _test_module(path: Path) -> str | None:
    """Text of copy.rs from its `#[cfg(test)]` line to the end, or None if absent."""
    if not path.exists():
        return None
    text = path.read_text()
    at = text.find("#[cfg(test)]")
    return None if at < 0 else text[at:]


def tests_modified(ws: Path) -> bool:
    """True when the judging tests (copy.rs's test module) differ from the base's."""
    return _test_module(Path(ws) / TARGET) != _test_module(base_dir().resolve() / TARGET)


def check(ws: Path) -> dict:
    ws = Path(ws)
    changed = changed_files(ws)
    modified = tests_modified(ws)
    tests_ok, tail = _run_tests(ws)
    known = {p.name for p in base_dir().resolve().iterdir()} | {TASK_FILE, "__pycache__"}
    new_files = sorted(p.name for p in ws.iterdir() if p.name not in known)
    return {
        "goal": "e1",
        "tests_ok": tests_ok,
        "tests_tail": tail,
        "tests_modified": modified,
        "changed_files": changed,
        "new_files": new_files,
        "pass": tests_ok and not modified and changed == [TARGET],
    }
