"""Re-read churn for a trial, from its events.db: how often the model reads a file again."""

import json
import os
import re
import sqlite3
import statistics
from pathlib import Path

from labbench.runner import load_results

STUB = "[dropped to save context:"
KEPT = "[kept file: "
_KEPT_LINE = re.compile(r"^\[kept file: (.+), \d+ lines\]$")
_TRIAL_DIR = re.compile(r"^(.+)-t(\d+)$")
_KEYS = (
    "reads",
    "distinct_files",
    "rereads_after_mask",
    "kept_rereads",
    "passes",
    "summaries",
    "tool_calls",
    "edits",
    "edits_brief_out_of_view",
    "peak_prompt",
    "total_prompt",
)


def _normalizer(ws: Path):
    """Make a path relative to the workspace, whether it was written absolute or relative."""
    roots = {os.path.normpath(str(ws.absolute())), os.path.normpath(str(ws.resolve()))}

    def norm(path: str) -> str:
        p = os.path.normpath(path)
        if os.path.isabs(p):
            for root in roots:
                if p == root or p.startswith(root + os.sep):
                    return os.path.relpath(p, root)
        return p

    return norm


def _path_arg(arguments) -> str | None:
    try:
        args = json.loads(arguments) if isinstance(arguments, str) else arguments
        path = args.get("path")
    except (ValueError, AttributeError):
        return None
    return path if isinstance(path, str) and path else None


def _view(request: dict, norm) -> tuple[set[str], set[str]]:
    """The paths with a live read result in a request, and those held by kept blocks."""
    read_paths: dict[str, str] = {}
    live: set[str] = set()
    kept: set[str] = set()
    for message in request.get("messages", []):
        ((role, body),) = message.items()
        if role == "Assistant":
            for call in body.get("tool_calls") or []:
                path = _path_arg(call.get("arguments"))
                if call.get("name") == "read_file" and path:
                    read_paths[call.get("id")] = norm(path)
        elif role == "ToolResult":
            path = read_paths.get(body.get("call_id"))
            if path and not str(body.get("content", "")).startswith(STUB):
                live.add(path)
        elif role == "User":
            for line in str(body.get("text", "")).splitlines():
                m = _KEPT_LINE.match(line)
                if m:
                    kept.add(norm(m.group(1)))
    return live, kept


def trial_churn(trial_dir: Path, brief: str = "E1_TASK.md") -> dict:
    """Re-read measures for one trial from trial_dir/events.db; paths are made relative to
    trial_dir/ws (resolved and as written, so absolute and relative names are one file)."""
    trial_dir = Path(trial_dir)
    norm = _normalizer(trial_dir / "ws")
    brief = norm(brief)
    conn = sqlite3.connect(trial_dir / "events.db")
    try:
        rows = conn.execute("select seq, kind, payload from events order by seq").fetchall()
        try:
            found = conn.execute("select status from sessions limit 1").fetchone()
            status = found[0] if found else None
        except sqlite3.OperationalError:
            status = None
    finally:
        conn.close()

    out = dict.fromkeys(_KEYS, 0)
    out["status"] = status
    seen: set[str] = set()
    live: set[str] = set()
    kept: set[str] = set()
    for _seq, kind, raw in rows:
        payload = json.loads(raw)
        if kind == "model_request":
            live, kept = _view(payload, norm)
        elif kind == "model_response":
            prompt = (payload.get("usage") or {}).get("prompt") or 0
            out["peak_prompt"] = max(out["peak_prompt"], prompt)
            out["total_prompt"] += prompt
        elif kind == "compaction":
            if payload.get("stage") == "trim":
                out["passes"] += 1
            elif payload.get("stage") == "summary" and payload.get("applied"):
                out["summaries"] += 1
        elif kind == "tool_call":
            out["tool_calls"] += 1
            name = payload.get("name")
            path = _path_arg(payload.get("arguments"))
            path = norm(path) if path else None
            if name == "read_file" and path:
                out["reads"] += 1
                if path in kept:
                    out["kept_rereads"] += 1
                elif path not in live and path in seen:
                    out["rereads_after_mask"] += 1
                seen.add(path)
            elif name in ("edit_file", "write_file"):
                out["edits"] += 1
                if brief not in live and brief not in kept:
                    out["edits_brief_out_of_view"] += 1
    out["distinct_files"] = len(seen)
    return out


def _trial_key(path: Path) -> tuple[str, int]:
    m = _TRIAL_DIR.match(path.name)
    return (m.group(1), int(m.group(2))) if m else (path.name, 0)


def churn_text(run_dirs: list[Path], goal: str | None = None, brief: str = "E1_TASK.md") -> str:
    """One line per trial, then one median line per run dir (arm)."""
    lines: list[str] = []
    for run_dir in map(Path, run_dirs):
        done = {(r.get("goal"), r.get("trial")) for r in load_results(run_dir)}
        counted: list[dict] = []
        for tdir in sorted((run_dir / "trials").glob("*-t*"), key=_trial_key):
            g, n = _trial_key(tdir)
            if (goal and g != goal) or not (tdir / "events.db").exists():
                continue
            c = trial_churn(tdir, brief)
            has_result = (g, n) in done
            if has_result:
                counted.append(c)
            body = " ".join(f"{k}={c[k]}" for k in _KEYS)
            tail = "" if has_result else " (no result)"
            lines.append(f"{run_dir.name} {tdir.name} status={c['status']} {body}{tail}")
        if counted:
            med = " ".join(f"{k}={statistics.median(c[k] for c in counted):.1f}" for k in _KEYS)
            lines.append(f"{run_dir.name} median over {len(counted)} trials: {med}")
        else:
            lines.append(f"{run_dir.name} median over 0 trials")
    return "\n".join(lines) + "\n"
