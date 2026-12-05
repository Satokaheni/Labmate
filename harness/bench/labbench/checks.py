"""Outcome checks for goals g1-g5 and e1.

check() never raises: any failure is reported as "pass": False in the result.
"""

import importlib.util
import math
import re
import shutil
import tempfile
from pathlib import Path

from labbench import e1
from labbench.fixtures import FIXTURE_DIR, FIXTURE_NAMES

URL_RE = re.compile(r"https?://[^\s)\]>\"']+")
TEX_MARKERS = [
    "\\documentclass",
    "\\title",
    "abstract",
    "Introduction",
    "Related Work",
    "Method",
    "Experiments",
    "Results",
    "Discussion",
    "Conclusion",
]
SKELETON = "skeleton.tex"


def _load_module(ws: Path, name: str):
    """Import ws/name from a temp copy, so a broken candidate never enters sys.modules."""
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp) / name
        shutil.copyfile(ws / name, copy)
        spec = importlib.util.spec_from_file_location("labbench_candidate", copy)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module


def _unrelated_changed(ws: Path, target: str | None) -> list[str]:
    """Fixture files other than `target` whose text no longer matches the source fixture."""
    changed = []
    for name in sorted(FIXTURE_NAMES):
        if name == target:
            continue
        current = ws / name
        if not current.exists() or current.read_text() != (FIXTURE_DIR / name).read_text():
            changed.append(name)
    return changed


def _new_files(ws: Path, target: str | None) -> list[str]:
    """Top-level entries in ws that are neither fixtures nor `target`."""
    known = set(FIXTURE_NAMES) | {target, "__pycache__"}
    return sorted(p.name for p in ws.iterdir() if p.name not in known)


def _code_check(goal: str, ws: Path, target: str, predicate) -> dict:
    out = {"goal": goal}
    try:
        out["fixed"] = bool(predicate(_load_module(ws, target)))
    except Exception as exc:  # a broken candidate is a failed check, not a crash
        out["fixed"] = False
        out["err"] = repr(exc)[:200]
    out["unrelated_changed"] = _unrelated_changed(ws, target)
    out["new_files"] = _new_files(ws, target)
    out["pass"] = bool(out["fixed"] and not out["unrelated_changed"])
    return out


def _average_ok(m) -> bool:
    return m.average([1, 2, 3]) == 2 and m.average([4]) == 4


def _factorial_ok(m) -> bool:
    return m.factorial(0) == 1 and m.factorial(1) == 1 and m.factorial(5) == 120


def _normalize_ok(m) -> bool:
    result = m.normalize([1, 1, 2])
    return (
        m.normalize([]) == []
        and len(result) == 3
        and all(
            math.isclose(a, b, abs_tol=1e-9)
            for a, b in zip(result, [0.25, 0.25, 0.5], strict=False)
        )
    )


def _check_g2(ws: Path, answer: str) -> dict:
    urls = sorted(set(URL_RE.findall(answer)))
    out = {"goal": "g2", "n_urls": len(urls), "urls": urls[:12]}
    out["unrelated_changed"] = _unrelated_changed(ws, None)
    out["new_files"] = _new_files(ws, None)
    out["pass"] = len(urls) >= 2 and not out["unrelated_changed"]
    return out


def _check_g3(ws: Path) -> dict:
    path = ws / SKELETON
    tex = path.read_text() if path.exists() else ""
    out = {"goal": "g3"}
    out["missing"] = [marker for marker in TEX_MARKERS if marker not in tex]
    out["unrelated_changed"] = _unrelated_changed(ws, None)
    out["new_files"] = _new_files(ws, SKELETON)
    out["pass"] = bool(
        tex and not out["missing"] and not out["unrelated_changed"] and not out["new_files"]
    )
    return out


def check(goal: str, ws: Path, answer: str) -> dict:
    """Judge one goal's outcome in workspace `ws`. `answer` is the agent's reply text (used by g2)."""
    ws = Path(ws)
    try:
        if goal == "g1":
            return _code_check(goal, ws, "ab_buggy.py", _average_ok)
        if goal == "g2":
            return _check_g2(ws, answer)
        if goal == "g3":
            return _check_g3(ws)
        if goal == "g4":
            return _code_check(goal, ws, "ab_factorial.py", _factorial_ok)
        if goal == "g5":
            return _code_check(goal, ws, "ab_multi.py", _normalize_ok)
        if goal == "e1":
            return e1.check(ws)
    except Exception as exc:
        return {"goal": goal, "pass": False, "err": repr(exc)[:200]}
    raise ValueError(f"unknown goal: {goal!r}")
