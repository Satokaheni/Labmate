"""Outcome checks for goals g1-g5 and e1.

check() never raises: any failure is reported as "pass": False in the result.
"""

import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

from labbench import e1
from labbench.fixtures import FIXTURE_DIR, FIXTURE_NAMES

# Mirrors `answer_urls` in crates/lm-core/src/guards.rs: scheme URLs plus bare `domain.tld/path`
# links (not preceded by `@`, `/` or `.`; `[` `]` end a URL; leading `*`/`_` emphasis is skipped), normalized by `_normalize_url` and de-duplicated.
URL_RE = re.compile(
    r"https?://[^\s<>\"'`\[\]]+|(?:^|[^\w@/.])[_*]*((?:[a-z0-9-]+\.)+[a-z]{2,}/[^\s<>\"'`\[\]]+)",
    re.IGNORECASE,
)
CANDIDATE_SCRIPT = Path(__file__).with_name("candidate_check.py")
CANDIDATE_TIMEOUT_S = 10
RESULT_MARKER = "LABBENCH_RESULT "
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


def _ascii_lower(text: str) -> str:
    return "".join(ch.lower() if ch.isascii() else ch for ch in text)


def _normalize_url(url: str) -> str:
    """Lowercase the host; strip the scheme, a leading `www.` and trailing `/.,;:)]*_`."""
    u = url.strip()
    lower = u.lower()
    if lower.startswith("https://"):
        u = u[8:]
    elif lower.startswith("http://"):
        u = u[7:]
    u = u.rstrip("/.,;:)]*_")
    host, slash, rest = u.partition("/")
    host = _ascii_lower(host)
    host = host.removeprefix("www.")
    return f"{host}{slash}{rest}"


def answer_urls(text: str) -> list[str]:
    """Normalized, de-duplicated URLs in `text`, in order of first appearance."""
    out: list[str] = []
    for match in URL_RE.finditer(text):
        normalized = _normalize_url(match.group(1) or match.group(0))
        if normalized and normalized not in out:
            out.append(normalized)
    return out


def _run_candidate(ws: Path, name: str, predicate_name: str) -> dict:
    """Run `predicate_name` on ws/name in a `python -I` subprocess with a 10 s timeout.

    Returns {"fixed": bool} plus "err" (the predicate or import raised) or "check_error"
    (the candidate timed out or crashed the interpreter).
    """
    with tempfile.TemporaryDirectory() as tmp:
        copy = Path(tmp) / name
        shutil.copyfile(ws / name, copy)
        proc = subprocess.Popen(
            [sys.executable, "-I", str(CANDIDATE_SCRIPT), str(copy), predicate_name],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            errors="replace",
            cwd=tmp,
            start_new_session=True,
        )
        try:
            stdout, stderr = proc.communicate(timeout=CANDIDATE_TIMEOUT_S)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                proc.kill()
            proc.communicate()
            return {"fixed": False, "check_error": "candidate timed out"}
    for line in reversed(stdout.splitlines()):
        if line.startswith(RESULT_MARKER):
            return json.loads(line[len(RESULT_MARKER) :])
    tail = [ln for ln in (stderr or stdout).splitlines() if ln.strip()]
    last = tail[-1][:200] if tail else f"exit {proc.returncode}"
    return {"fixed": False, "check_error": f"candidate crashed: {last}"}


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
    result = _run_candidate(ws, target, predicate.__name__)
    out["fixed"] = bool(result.get("fixed"))
    for key in ("err", "check_error"):
        if key in result:
            out[key] = result[key]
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
    urls = sorted(answer_urls(answer))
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
