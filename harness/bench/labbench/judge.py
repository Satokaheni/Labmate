"""Judging for goals whose pass needs a human or model verdict (g2)."""

from __future__ import annotations

import json
from pathlib import Path

from labbench.runner import load_results, trial_dir, write_results

RUBRIC = Path(__file__).resolve().parents[1] / "rubrics" / "g2.md"
VERDICTS = ("pass", "fail")


def pending(out: Path) -> list[dict]:
    """Pending trials with the paths a judge needs to read: the answer and the trace."""
    items = []
    for row in load_results(out):
        if row["judge"] != "pending":
            continue
        tdir = trial_dir(out, row["goal"], row["trial"])
        items.append(
            {
                "goal": row["goal"],
                "trial": row["trial"],
                "answer": str(tdir / "answer.txt"),
                "trace": str(tdir / "events.db"),
                "rubric": str(RUBRIC),
            }
        )
    return items


def record(out: Path, goal: str, trial: int, verdict: str, reason: str) -> None:
    """Store a verdict under judge/ and update the matching results.jsonl row."""
    if verdict not in VERDICTS:
        raise ValueError(f"verdict must be one of {VERDICTS}, got {verdict!r}")
    out = Path(out)
    rows = load_results(out)
    matches = [r for r in rows if r["goal"] == goal and r["trial"] == trial]
    if not matches:
        raise ValueError(f"no trial {goal}-t{trial} in {out}")
    if matches[0]["judge"] is None:
        raise ValueError(f"goal {goal} is not judged; nothing to record")

    # Validation is done; only now write the verdict file and the updated row.
    judge_dir = out / "judge"
    judge_dir.mkdir(exist_ok=True)
    payload = {"goal": goal, "trial": trial, "verdict": verdict, "reason": reason}
    (judge_dir / f"{goal}-t{trial}.json").write_text(json.dumps(payload, indent=2))
    for row in matches:
        row["judge"] = verdict
    write_results(out, rows)
