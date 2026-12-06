"""Blind judging: hide which run produced an answer, then record the judges' verdicts."""

from __future__ import annotations

import json
import random
import sqlite3
import string
from pathlib import Path

from labbench import judge
from labbench.runner import load_results, trial_dir

RESULT_CAP = 8000
ID_LENGTH = 4
FIELDS = {"verdict", "reason", "items", "claims_supported", "claims_total"}


def map_path(out: Path) -> Path:
    out = Path(out)
    return out.parent / f"{out.name}-map.json"


def _redact(text: str, ws: Path, run: Path) -> str:
    """Replace the trial's workspace path with <ws> first (it sits inside the run dir)."""
    for path, tag in ((ws, "<ws>"), (run, "<run>")):
        for variant in {str(path), str(path.resolve())}:
            text = text.replace(variant, tag)
    return text


def evidence(db_path: Path) -> list[dict]:
    """The run's non-finish tool calls with their results, in call order."""
    db = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
    try:
        events = db.execute(
            "SELECT kind, payload FROM events WHERE kind IN ('tool_call','tool_result') "
            "ORDER BY seq"
        ).fetchall()
    finally:
        db.close()
    calls: dict[str, dict] = {}
    order: list[str] = []
    for kind, payload in events:
        p = json.loads(payload)
        if kind == "tool_call":
            if p.get("name") == "finish":
                continue
            calls[p["id"]] = {"tool": p["name"], "arguments": p.get("arguments"), "result": ""}
            order.append(p["id"])
        elif p.get("id") in calls:
            out = p.get("full_content") or p.get("content") or ""
            if not isinstance(out, str):
                out = json.dumps(out)
            calls[p["id"]]["result"] = out[:RESULT_CAP]
    return [calls[c] for c in order]


def _new_id(used: set[str]) -> str:
    rng = random.SystemRandom()
    while True:
        bid = "".join(rng.choices(string.ascii_lowercase, k=ID_LENGTH))
        if bid not in used:
            used.add(bid)
            return bid


def blind(out: Path, runs: list[Path], goal: str = "g2") -> list[str]:
    """Write the blind set under out and its id map beside it; return the ids, sorted."""
    out = Path(out).absolute()
    mpath = map_path(out)
    if out.exists() and (not out.is_dir() or any(out.iterdir())):
        raise ValueError(f"{out} must not exist or be empty")
    if mpath.exists():
        raise ValueError(f"{mpath} already exists; refusing to overwrite it")
    trials = []
    for run in map(lambda r: Path(r).absolute(), runs):
        for row in load_results(run):
            if row["goal"] == goal and row.get("status") != "search_down":
                trials.append((run, row["trial"]))
    if not trials:
        raise ValueError(f"no {goal} trials to blind in {', '.join(map(str, runs))}")
    random.SystemRandom().shuffle(trials)
    # Everything is read before anything is written, so a bad trial leaves no half-written set.
    used: set[str] = set()
    mapping = {}
    files: list[tuple[str, str, str]] = []
    for run, trial in trials:
        tdir = trial_dir(run, goal, trial)
        ws = tdir / "ws"
        answer = tdir / "answer.txt"
        text = answer.read_text() if answer.exists() else ""
        db = tdir / "events.db"
        try:
            rows = evidence(db)
        except sqlite3.Error as e:
            raise ValueError(f"{run.name} {goal}-t{trial}: cannot read {db}: {e}") from e
        bid = _new_id(used)
        files.append((bid, _redact(text, ws, run), _redact(json.dumps(rows, indent=1), ws, run)))
        mapping[bid] = {"run": str(run), "goal": goal, "trial": trial}
    out.mkdir(parents=True, exist_ok=True)
    for bid, answer_text, evidence_text in files:
        d = out / bid
        d.mkdir()
        (d / "answer.txt").write_text(answer_text)
        (d / "evidence.json").write_text(evidence_text)
    mpath.write_text(json.dumps(mapping, indent=1))
    return sorted(mapping)


def _check_verdict(bid: str, v: object, entry: dict) -> tuple[list[bool] | None, tuple | None]:
    where = f"{bid}"
    if not isinstance(v, dict):
        raise ValueError(f"{where}: verdict entry must be an object")
    unknown = set(v) - FIELDS
    if unknown:
        raise ValueError(f"{where}: unknown fields {sorted(unknown)}")
    if v.get("verdict") not in judge.VERDICTS:
        raise ValueError(f"{where}: verdict must be one of {judge.VERDICTS}")
    if not isinstance(v.get("reason"), str) or not v["reason"].strip():
        raise ValueError(f"{where}: reason must be a non-empty string")
    items = v.get("items")
    if items is not None:
        if (
            not isinstance(items, list)
            or len(items) != judge.ITEM_COUNT
            or not all(isinstance(i, bool) for i in items)
        ):
            raise ValueError(f"{where}: items must be {judge.ITEM_COUNT} booleans")
        if v["verdict"] == "pass" and not all(items):
            raise ValueError(f"{where}: a pass verdict cannot have a failed item")
        if v["verdict"] == "fail" and all(items):
            raise ValueError(f"{where}: a fail verdict needs at least one failed item")
    claims = None
    if ("claims_supported" in v) != ("claims_total" in v):
        raise ValueError(f"{where}: claims_supported and claims_total go together")
    if "claims_total" in v:
        s, t = v["claims_supported"], v["claims_total"]
        if not all(isinstance(n, int) and not isinstance(n, bool) for n in (s, t)):
            raise ValueError(f"{where}: claim counts must be integers")
        if t < 1 or not 0 <= s <= t:
            raise ValueError(f"{where}: claims need 0 <= supported <= total, total >= 1")
        claims = (s, t)
    rows = load_results(Path(entry["run"]))
    match = [r for r in rows if r["goal"] == entry["goal"] and r["trial"] == entry["trial"]]
    if not match:
        raise ValueError(f"{where}: no trial {entry['goal']}-t{entry['trial']} in {entry['run']}")
    if match[0]["judge"] is None:
        raise ValueError(f"{where}: goal {entry['goal']} is not judged")
    return items, claims


def unblind(verdicts_path: Path, map_file: Path, judge_name: str) -> int:
    """Record every verdict; validate all of them first so a bad file writes nothing."""
    verdicts = json.loads(Path(verdicts_path).read_text())
    mapping = json.loads(Path(map_file).read_text())
    if not isinstance(verdicts, dict):
        raise ValueError("verdicts file must be an object keyed by blind id")
    plan = []
    for bid, v in verdicts.items():
        if bid not in mapping:
            raise ValueError(f"id {bid!r} is not in the map")
        items, claims = _check_verdict(bid, v, mapping[bid])
        plan.append((bid, v, items, claims))
    for bid, v, items, claims in plan:
        e = mapping[bid]
        reason = f"[blind {bid}, {judge_name}] {v['reason']}"
        judge.record(
            Path(e["run"]), e["goal"], e["trial"], v["verdict"], reason, items=items, claims=claims
        )
    return len(plan)
