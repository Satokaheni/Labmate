"""Pass-rate intervals, seeded bootstrap, and the per-goal summary table."""

from __future__ import annotations

import math
import random
import statistics
from pathlib import Path

from labbench.runner import load_results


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
    """A trial passes when its check passes and, for judged goals, the judge said pass."""
    if not row["check"]["pass"]:
        return False
    return row["judge"] is None or row["judge"] == "pass"


def _tokens(row: dict) -> int:
    usage = (row.get("harness") or {}).get("usage") or {}
    return int(usage.get("prompt", 0)) + int(usage.get("completion", 0))


def _goals(rows: list[dict]) -> list[str]:
    seen: list[str] = []
    for row in rows:
        if row["goal"] not in seen:
            seen.append(row["goal"])
    return seen


def _passing(rows: list[dict], goal: str) -> list[dict]:
    return [r for r in rows if r["goal"] == goal and passed(r)]


def summary_text(run_dirs: list[Path]) -> str:
    """Per-goal table for one run; with two runs, also deltas and bootstrap intervals."""
    lines: list[str] = []
    runs = [(Path(d), load_results(Path(d))) for d in run_dirs]
    for path, rows in runs:
        if any(r.get("plumbing") for r in rows):
            lines.append(f"{path.name}: plumbing check, not a benchmark result (table omitted)")
            continue
        lines.append(f"run {path.name}")
        lines.append(
            f"{'goal':<6}{'passes/n':>10}{'wilson 95%':>20}{'median s':>11}{'median tok':>12}{'pending':>9}"
        )
        for goal in _goals(rows):
            goal_rows = [r for r in rows if r["goal"] == goal]
            ok = _passing(rows, goal)
            lo, hi = wilson(len(ok), len(goal_rows))
            pending = sum(1 for r in goal_rows if r["judge"] == "pending")
            med_s = f"{statistics.median(r['elapsed_s'] for r in ok):.1f}" if ok else "-"
            med_tok = f"{statistics.median(_tokens(r) for r in ok):.0f}" if ok else "-"
            lines.append(
                f"{goal:<6}{f'{len(ok)}/{len(goal_rows)}':>10}"
                f"{f'[{lo:.2f}, {hi:.2f}]':>20}{med_s:>11}{med_tok:>12}{pending:>9}"
            )
        lines.append("")

    if len(runs) == 2 and not any(r.get("plumbing") for _, rows in runs for r in rows):
        (pa, ra), (pb, rb) = runs
        lines.append(f"delta {pb.name} - {pa.name}")
        for goal in _goals(ra):
            if goal not in _goals(rb):
                continue
            na = sum(1 for r in ra if r["goal"] == goal)
            nb = sum(1 for r in rb if r["goal"] == goal)
            rate_delta = len(_passing(rb, goal)) / nb - len(_passing(ra, goal)) / na
            line = f"{goal:<6} pass-rate {rate_delta:+.2f}"
            a_s = [r["elapsed_s"] for r in _passing(ra, goal)]
            b_s = [r["elapsed_s"] for r in _passing(rb, goal)]
            if a_s and b_s:
                d, lo, hi = bootstrap_median_diff(a_s, b_s)
                line += f"  median s {d:+.1f} [{lo:+.1f}, {hi:+.1f}]"
            lines.append(line)
    return "\n".join(lines) + "\n"
