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
_RETURNED = re.compile(r"returned (\d+) chars")
_KEYS = (
    "reads",
    "distinct_files",
    "rereads_after_mask",
    "rereads_after_summary",
    "kept_rereads_current",
    "kept_rereads_stale",
    "passes",
    "note_only_passes",
    "passes_above_target",
    "summaries",
    "overflows",
    "masked_chars_kept",
    "masked_chars_reads",
    "masked_chars_other",
    "tool_calls",
    "edits",
    "edits_brief_out_of_view",
    "peak_prompt",
    "total_prompt",
)


def _normalizer(*workspaces: Path | str):
    """Make a path relative to a workspace, whether it was written absolute or relative."""
    roots = set()
    for ws in workspaces:
        ws = Path(ws)
        roots |= {os.path.normpath(str(ws.absolute())), os.path.normpath(str(ws.resolve()))}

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


def _view(request: dict, norm) -> tuple[set[str], set[str], set[str], dict[str, tuple[str, int]]]:
    """From a request: the paths with a live read result, the paths whose read is a stub, the
    paths held by kept blocks, and each stubbed result's (kind, chars) by call id. The kind is
    "read" for a read_file or read_symbol stub, else "other"."""
    read_paths: dict[str, str] = {}
    names: dict[str, tuple[str, str | None]] = {}
    live: set[str] = set()
    stubbed: set[str] = set()
    kept: set[str] = set()
    stubs: dict[str, tuple[str, int]] = {}
    for message in request.get("messages", []):
        ((role, body),) = message.items()
        if role == "Assistant":
            for call in body.get("tool_calls") or []:
                path = _path_arg(call.get("arguments"))
                names[call.get("id")] = (call.get("name"), norm(path) if path else None)
                if call.get("name") == "read_file" and path:
                    read_paths[call.get("id")] = norm(path)
        elif role == "ToolResult":
            cid = body.get("call_id")
            text = str(body.get("content", ""))
            path = read_paths.get(cid)
            if text.startswith(STUB):
                if path:
                    stubbed.add(path)
                m = _RETURNED.search(text)
                name, _ = names.get(cid, (None, None))
                kind = "read" if name in ("read_file", "read_symbol") else "other"
                stubs[cid] = (kind, int(m.group(1)) if m else 0)
            elif path:
                live.add(path)
        elif role == "User":
            for line in str(body.get("text", "")).splitlines():
                m = _KEPT_LINE.match(line)
                if m:
                    kept.add(norm(m.group(1)))
    # Stubs of kept files count as "kept", not as plain reads.
    for cid, (kind, chars) in list(stubs.items()):
        name, path = names.get(cid, (None, None))
        if kind == "read" and path in kept:
            stubs[cid] = ("kept", chars)
    return live, stubbed, kept, stubs


def _goal_workspace(rows) -> str | None:
    for _seq, kind, raw in rows:
        if kind == "goal":
            ws = json.loads(raw).get("workspace")
            return ws if isinstance(ws, str) and ws else None
    return None


def trial_churn(trial_dir: Path, brief: str = "E1_TASK.md") -> dict:
    """Re-read measures for one trial from trial_dir/events.db; paths are made relative to the
    goal event's workspace and to trial_dir/ws (resolved and as written, so absolute and relative
    names are one file)."""
    trial_dir = Path(trial_dir)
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
    goal_ws = _goal_workspace(rows)
    norm = _normalizer(*([goal_ws] if goal_ws else []), trial_dir / "ws")
    brief = norm(brief)

    out = dict.fromkeys(_KEYS, 0)
    out["status"] = status
    seen: set[str] = set()
    live: set[str] = set()
    stubbed: set[str] = set()
    kept: set[str] = set()
    prev_stubs: set[str] = set()
    after_trim = False  # a trim or overflow pass ran since the last request
    edited: set[str] = set()  # paths edited successfully since the latest note was placed
    calls: dict[str, tuple[str | None, str | None]] = {}
    for _seq, kind, raw in rows:
        payload = json.loads(raw)
        if kind == "model_request":
            live, stubbed, kept, stubs = _view(payload, norm)
            if payload.get("purpose") == "summary":
                continue  # asked about the untrimmed history: it shows no new stubs
            if after_trim:
                for cid, (what, chars) in stubs.items():
                    if cid not in prev_stubs:
                        out[f"masked_chars_{what if what != 'read' else 'reads'}"] += chars
                after_trim = False
            prev_stubs = set(stubs)
        elif kind == "model_response":
            prompt = (payload.get("usage") or {}).get("prompt") or 0
            out["peak_prompt"] = max(out["peak_prompt"], prompt)
            out["total_prompt"] += prompt
        elif kind == "compaction":
            stage = payload.get("stage")
            masked = (payload.get("masked_results") or 0) + (payload.get("masked_args") or 0)
            if stage == "trim":
                if masked:
                    out["passes"] += 1
                    target = payload.get("target")
                    after = payload.get("estimate_after")
                    if target is not None and after is not None and after > target:
                        out["passes_above_target"] += 1
                else:
                    out["note_only_passes"] += 1
                edited.clear()
                after_trim = True
            elif stage == "overflow":
                out["overflows"] += 1
                after_trim = True
                if masked or payload.get("kept_files"):
                    edited.clear()
            elif stage == "summary" and payload.get("applied"):
                out["summaries"] += 1
                edited.clear()
        elif kind == "tool_call":
            out["tool_calls"] += 1
            name = payload.get("name")
            path = _path_arg(payload.get("arguments"))
            path = norm(path) if path else None
            calls[payload.get("id")] = (name, path)
            if name == "read_file" and path:
                out["reads"] += 1
                if path in kept:
                    stale = path in edited
                    out["kept_rereads_stale" if stale else "kept_rereads_current"] += 1
                elif path in live:
                    pass
                elif path in stubbed:
                    out["rereads_after_mask"] += 1
                elif path in seen:
                    out["rereads_after_summary"] += 1
                seen.add(path)
            elif name in ("edit_file", "write_file"):
                out["edits"] += 1
                if brief not in live and brief not in kept:
                    out["edits_brief_out_of_view"] += 1
        elif kind == "tool_result":
            name, path = calls.get(payload.get("id"), (None, None))
            if name in ("edit_file", "write_file") and path and not payload.get("is_error"):
                edited.add(path)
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
