"""Interleaved arms: several configurations of one model run trial by trial, side by side.

A mid-run failure (search going down, a dropped tunnel) then hits every arm alike instead of only
the arms that happened to run later. Each arm gets an ordinary run directory.
"""

from __future__ import annotations

import datetime as dt
import random
import re
import sys
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from labbench.runner import (
    MAX_CONSECUTIVE_MODEL_ERRORS,
    Run,
    RunAborted,
    close_run,
    e1_available,
    load_goals,
    open_run,
    run_one,
    streak_message,
    validate_run,
)

ARM_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]*")


@dataclass
class Arm:
    name: str
    goals: list[str]
    sets: list[str] = field(default_factory=list)


@dataclass
class Plan:
    path: Path
    model: str
    seed: int
    trials: int | None
    arms: list[Arm]


def _sets_from_file(path: Path) -> list[str]:
    try:
        text = path.read_text()
    except OSError as e:
        raise ValueError(f"cannot read sets_file {path}: {e}") from e
    lines = (line.strip() for line in text.splitlines())
    return [line for line in lines if line and not line.startswith("#")]


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def load_plan(path: Path) -> Plan:
    """Parse and validate a plan file; raises ValueError for anything wrong with it."""
    path = Path(path)
    try:
        data = tomllib.loads(path.read_text())
    except OSError as e:
        raise ValueError(f"cannot read plan {path}: {e}") from e
    except tomllib.TOMLDecodeError as e:
        raise ValueError(f"plan {path} is not valid TOML: {e}") from e
    model = data.get("model")
    if not isinstance(model, str) or not model:
        raise ValueError(f"plan {path}: `model` is required (a models.toml name)")
    seed = data.get("seed", 0)
    if not _is_int(seed):
        raise ValueError(f"plan {path}: `seed` must be an integer")
    trials = data.get("trials")
    if trials is not None and (not _is_int(trials) or trials < 1):
        raise ValueError(f"plan {path}: `trials` must be a positive integer")
    known = load_goals()
    arms: list[Arm] = []
    for raw in data.get("arm") or []:
        name = raw.get("name")
        if not isinstance(name, str) or not ARM_NAME.fullmatch(name):
            raise ValueError(f"plan {path}: arm name {name!r} must match [A-Za-z0-9_.-]+")
        if any(a.name == name for a in arms):
            raise ValueError(f"plan {path}: duplicate arm name {name!r}")
        goals = raw.get("goals")
        if not isinstance(goals, list) or not goals or not all(isinstance(g, str) for g in goals):
            raise ValueError(f"plan {path}: arm {name!r} needs a non-empty `goals` list")
        for goal in goals:
            if goal not in known:
                raise ValueError(f"plan {path}: arm {name!r} has unknown goal {goal!r}")
        listed = raw.get("sets", [])
        if not isinstance(listed, list) or not all(isinstance(s, str) for s in listed):
            raise ValueError(f"plan {path}: arm {name!r} `sets` must be a list of strings")
        sets = []
        if "sets_file" in raw:
            sets = _sets_from_file(path.parent / raw["sets_file"])
        arms.append(Arm(name, list(goals), sets + listed))
    if not arms:
        raise ValueError(f"plan {path}: no [[arm]] entries")
    return Plan(path, model, seed, trials, arms)


def schedule(plan: Plan, arms: list[Arm], trials_for) -> list[tuple[str, int, Arm]]:
    """The (goal, trial, arm) sequence: goals by first appearance, arms shuffled per trial."""
    goals: list[str] = []
    for arm in arms:
        goals += [g for g in arm.goals if g not in goals]
    order: list[tuple[str, int, Arm]] = []
    for goal in goals:
        sharing = [a for a in arms if goal in a.goals]
        for trial in range(1, trials_for(goal) + 1):
            shuffled = list(sharing)
            random.Random(plan.seed * 1000 + trial).shuffle(shuffled)
            order += [(goal, trial, arm) for arm in shuffled]
    return order


def run_matrix(
    plan_path: Path,
    runs_dir: Path,
    date: str,
    skip_arms: list[str] | None = None,
    server_info: dict | None = None,
    price_per_hour: float | None = None,
    harness_config: Path | None = None,
    cap_s: float | None = None,
    plumbing: bool = False,
) -> dict[str, dict]:
    """Run a plan's arms interleaved; returns each opened arm's meta, by arm name.

    Each arm runs in `<runs_dir>/<arm>-<date>`, opened at its first trial (so an arm that never
    starts leaves no directory). An exit-2 trial or 3 consecutive model_error trials across all
    arms abort everything, and every opened arm records the same reason. An unexpected exception
    is recorded as `crashed: <exception>` in every opened arm, then re-raised.
    """
    plan = load_plan(plan_path)
    skip = list(skip_arms or [])
    for name in skip:
        if all(a.name != name for a in plan.arms):
            raise ValueError(f"--skip-arm {name!r} is not an arm of {plan_path}")
    arms = [a for a in plan.arms if a.name not in skip]
    if not arms:
        raise ValueError("every arm of the plan was skipped; nothing to run")
    try:
        dt.date.fromisoformat(date)
    except ValueError as e:
        raise ValueError(f"--date must be YYYY-MM-DD, got {date!r}") from e
    runs_dir = Path(runs_dir).resolve()
    outs = {a.name: runs_dir / f"{a.name}-{date}" for a in arms}
    for arm in arms:  # nothing is created until every arm is known to be openable
        validate_run("labmate", arm.goals, outs[arm.name], plan.model, arm.sets, harness_config)
    cfg = load_goals()
    all_names = [a.name for a in arms]

    def trials_for(goal: str) -> int:
        return plan.trials if plan.trials is not None else cfg[goal]["trials"]

    opened: dict[str, Run] = {}
    streak = 0
    aborted: str | None = None
    current: Arm | None = None
    try:
        for goal, trial, arm in schedule(plan, arms, trials_for):
            if not e1_available(goal):
                continue
            current = arm
            if arm.name not in opened:
                opened[arm.name] = open_run(
                    "labmate",
                    arm.goals,
                    outs[arm.name],
                    model=plan.model,
                    plumbing=plumbing,
                    server_info=server_info,
                    price_per_hour=price_per_hour,
                    harness_config=harness_config,
                    sets=arm.sets,
                    extra_meta={
                        "matrix": {
                            "plan": str(plan.path),
                            "seed": plan.seed,
                            "arms": all_names,
                        }
                    },
                )
            cap = cap_s if cap_s is not None else cfg[goal]["cap_s"]
            _, streak = run_one(opened[arm.name], goal, trial, cap, streak)
            if streak >= MAX_CONSECUTIVE_MODEL_ERRORS:
                aborted = streak_message(streak)
                print(aborted, file=sys.stderr)
                break
    except RunAborted:
        assert current is not None
        aborted = f"arm {current.name}: {opened[current.name].meta['aborted']}"
        raise
    except KeyboardInterrupt:
        aborted = "interrupted"
        raise
    except BaseException as e:  # a bug, not a trial: meta must not look complete
        aborted = f"crashed: {e!r}"
        raise
    finally:
        for run in opened.values():
            close_run(run, aborted)
    return {name: run.meta for name, run in opened.items()}
