"""Pass-rate intervals, seeded bootstrap, pass rules, and the per-goal summary table."""

from __future__ import annotations

import datetime as dt
import json
import math
import random
import statistics
from pathlib import Path

from labbench.runner import load_results

COUNTABLE_STATUSES = ("done", "blocked")
# Infrastructure failures (a dropped tunnel, a bad config), not the model getting it wrong.
ERROR_STATUSES = ("model_error", "error")
SEARCH_DOWN = "search_down"


def wilson(k: int, n: int, z: float = 1.96) -> tuple[float, float]:
    """Wilson score interval for k successes in n trials."""
    if n == 0:
        return (0.0, 1.0)
    p = k / n
    z2 = z * z
    denom = 1 + z2 / n
    centre = (p + z2 / (2 * n)) / denom
    half = z * math.sqrt(p * (1 - p) / n + z2 / (4 * n * n)) / denom
    return (max(0.0, centre - half), min(1.0, centre + half))


def _percentile(sorted_values: list[float], q: float) -> float:
    pos = q / 100 * (len(sorted_values) - 1)
    lo = math.floor(pos)
    hi = math.ceil(pos)
    frac = pos - lo
    return sorted_values[lo] * (1 - frac) + sorted_values[hi] * frac


def bootstrap_median_diff(
    a: list[float], b: list[float], seed: int = 0, resamples: int = 1000
) -> tuple[float, float, float]:
    """Median(b) - median(a), with 2.5th and 97.5th percentiles from a seeded bootstrap."""
    if not a or not b:
        raise ValueError("bootstrap needs non-empty samples")
    rng = random.Random(seed)
    diffs = []
    for _ in range(resamples):
        resample_a = [rng.choice(a) for _ in a]
        resample_b = [rng.choice(b) for _ in b]
        diffs.append(statistics.median(resample_b) - statistics.median(resample_a))
    diffs.sort()
    point = statistics.median(b) - statistics.median(a)
    return (point, _percentile(diffs, 2.5), _percentile(diffs, 97.5))


def passed(row: dict) -> bool:
    """A trial passes only if its check passes, it did not time out, its status is done or
    blocked, and (for judged goals) the judge said pass."""
    if not row["check"]["pass"] or row["timed_out"]:
        return False
    if row["status"] not in COUNTABLE_STATUSES:
        return False
    return row["judge"] is None or row["judge"] == "pass"


def _tokens(row: dict) -> int:
    usage = (row.get("harness") or {}).get("usage") or {}
    return int(usage.get("prompt", 0)) + int(usage.get("completion", 0))


def _refusals(row: dict) -> int:
    """Guard refusals in one trial; a missing harness result or key counts as 0."""
    return int((row.get("harness") or {}).get("guard_refusals", 0) or 0)


def _compactions(row: dict) -> int:
    """Compactions plus summaries in one trial; a missing harness result or key counts as 0."""
    h = row.get("harness") or {}
    return int(h.get("compactions", 0) or 0) + int(h.get("summaries", 0) or 0)


def _goals(rows: list[dict]) -> list[str]:
    seen: list[str] = []
    for row in rows:
        if row["goal"] not in seen:
            seen.append(row["goal"])
    return seen


def _goal_rows(rows: list[dict], goal: str) -> list[dict]:
    """Rows that count: trials skipped because search was down are left out."""
    return [r for r in rows if r["goal"] == goal and r["status"] != SEARCH_DOWN]


def _passing(rows: list[dict], goal: str) -> list[dict]:
    return [r for r in _goal_rows(rows, goal) if passed(r)]


def _run_header(path: Path) -> list[str]:
    """Header line, then ABORTED and sets lines when meta.json has them."""
    meta_path = path / "meta.json"
    if not meta_path.exists():
        return [f"run {path.name}"]
    meta = json.loads(meta_path.read_text())
    lines = [_wall_line(path, meta)]
    if meta.get("aborted"):
        lines.append(f"ABORTED: {meta['aborted']}")
    if meta.get("sets"):
        lines.append("sets: " + " ".join(meta["sets"]))
    return lines


def _wall_line(path: Path, meta: dict) -> str:
    """Name plus, when meta.json has timestamps, wall hours and (if priced) cost."""
    if not meta.get("start") or not meta.get("end"):
        return f"run {path.name}  (wall time unknown: run did not finish)"
    start = dt.datetime.fromisoformat(meta["start"])
    end = dt.datetime.fromisoformat(meta["end"])
    hours = (end - start).total_seconds() / 3600
    line = f"run {path.name}  wall {hours:.3f} h"
    if meta.get("price_per_hour") is not None:
        line += f", cost ${hours * meta['price_per_hour']:.2f}"
    return line


def _pass_cell(ok: list[dict], total: int) -> str:
    lo, hi = wilson(len(ok), total)
    return f"{len(ok)}/{total}", f"[{lo:.2f}, {hi:.2f}]"


def _single_run(path: Path, rows: list[dict]) -> list[str]:
    lines = _run_header(path)
    lines.append(
        f"{'goal':<6}{'passes/n':>10}{'wilson 95%':>18}{'median s':>10}{'median tok':>12}"
        f"{'timeouts':>10}{'errors':>8}{'blocked':>9}{'pending':>9}{'refusals':>10}"
        f"{'skipped':>9}{'search fail':>13}{'compactions':>13}"
    )
    for goal in _goals(rows):
        goal_rows = _goal_rows(rows, goal)
        ok = _passing(rows, goal)
        count, interval = _pass_cell(ok, len(goal_rows))
        med_s = f"{statistics.median(r['elapsed_s'] for r in ok):.1f}" if ok else "-"
        med_tok = f"{statistics.median(_tokens(r) for r in ok):.0f}" if ok else "-"
        timeouts = sum(1 for r in goal_rows if r["timed_out"])
        errors = sum(1 for r in goal_rows if r["status"] in ERROR_STATUSES)
        blocked = sum(1 for r in ok if r["status"] == "blocked")
        pending = sum(1 for r in goal_rows if r["judge"] == "pending")
        refusals = sum(_refusals(r) for r in goal_rows)
        skipped = sum(1 for r in rows if r["goal"] == goal and r["status"] == SEARCH_DOWN)
        search_fail = sum(int(r.get("search_failures", 0) or 0) for r in goal_rows)
        compactions = sum(_compactions(r) for r in goal_rows)
        lines.append(
            f"{goal:<6}{count:>10}{interval:>18}{med_s:>10}{med_tok:>12}"
            f"{timeouts:>10}{errors:>8}{blocked:>9}{pending:>9}{refusals:>10}"
            f"{skipped:>9}{search_fail:>13}{compactions:>13}"
        )
    unreadable = sum(1 for r in rows if r.get("search_count_error"))
    if unreadable:
        lines.append(
            f"{unreadable} trial(s) had unreadable event logs; their search counts are unknown"
        )
    return lines + [""]


def _delta_lines(name_a: str, ra: list[dict], name_b: str, rb: list[dict]) -> list[str]:
    lines = [
        f"delta {name_b} - {name_a}  (a win is claimed only where the two pass intervals "
        "do not overlap)"
    ]
    for goal in _goals(ra):
        if goal not in _goals(rb):
            continue
        na = len(_goal_rows(ra, goal))
        nb = len(_goal_rows(rb, goal))
        if not na or not nb:
            continue
        ok_a = _passing(ra, goal)
        ok_b = _passing(rb, goal)
        lo_a, hi_a = wilson(len(ok_a), na)
        lo_b, hi_b = wilson(len(ok_b), nb)
        verdict = "separate" if lo_b > hi_a or lo_a > hi_b else "overlap"
        rate_delta = len(ok_b) / nb - len(ok_a) / na
        line = (
            f"{goal:<6}{len(ok_a)}/{na} [{lo_a:.2f}, {hi_a:.2f}] vs "
            f"{len(ok_b)}/{nb} [{lo_b:.2f}, {hi_b:.2f}] {verdict}  "
            f"pass-rate {rate_delta:+.2f}"
        )
        if ok_a and ok_b:
            d, lo, hi = bootstrap_median_diff(
                [r["elapsed_s"] for r in ok_a], [r["elapsed_s"] for r in ok_b]
            )
            line += f"  median s {d:+.1f} [{lo:+.1f}, {hi:+.1f}]"
            d, lo, hi = bootstrap_median_diff(
                [_tokens(r) for r in ok_a], [_tokens(r) for r in ok_b]
            )
            line += f"  median tok {d:+.0f} [{lo:+.0f}, {hi:+.0f}]"
        lines.append(line)
    return lines


def summary_text(run_dirs: list[Path]) -> str:
    """Per-goal table for each run; with two runs, also the per-goal delta with intervals."""
    lines: list[str] = []
    runs = [(Path(d), load_results(Path(d))) for d in run_dirs]
    for path, rows in runs:
        if any(r.get("plumbing") for r in rows):
            lines.append(f"{path.name}: plumbing check, not a benchmark result (table omitted)")
            continue
        lines.extend(_single_run(path, rows))

    if len(runs) == 2 and not any(r.get("plumbing") for _, rows in runs for r in rows):
        (pa, ra), (pb, rb) = runs
        lines.extend(_delta_lines(pa.name, ra, pb.name, rb))
    return "\n".join(lines) + "\n"
