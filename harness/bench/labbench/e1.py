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


def _run_tests(ws: Path) -> bool:
    try:
        done = subprocess.run(
            ["cargo", "test", "-p", "optcg_core"],
            cwd=Path(ws) / "engine",
            env=cargo_env(),
            capture_output=True,
            timeout=TEST_TIMEOUT_S,
        )
    except (subprocess.TimeoutExpired, OSError):
        return False
    return done.returncode == 0


def check(ws: Path) -> dict:
    ws = Path(ws)
    changed = changed_files(ws)
    tests_ok = _run_tests(ws)
    return {
        "goal": "e1",
        "tests_ok": tests_ok,
        "changed_files": changed,
        "pass": tests_ok and changed == [TARGET],
    }
