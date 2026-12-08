#!/usr/bin/env python3
"""Labmate harness benchmark CLI: run trials, judge pending answers, summarize runs."""

import argparse
import json
import sys
from pathlib import Path

from labbench import blind, judge
from labbench.churn import churn_text
from labbench.matrix import run_matrix
from labbench.runner import run_trials
from labbench.stats import effects_text, summary_text


def _parse_items(text: str | None) -> list[bool] | None:
    if text is None:
        return None
    parts = text.split(",")
    if len(parts) != 4 or any(p not in ("0", "1") for p in parts):
        raise ValueError(f"--items needs four comma-separated 1/0 values, got {text!r}")
    return [p == "1" for p in parts]


def _parse_claims(text: str | None) -> tuple[int, int] | None:
    if text is None:
        return None
    try:
        supported, total = text.split("/")
        return int(supported), int(total)
    except ValueError:
        raise ValueError(f"--claims needs S/T with integers, got {text!r}") from None


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="bench/run.py")
    sub = parser.add_subparsers(dest="cmd", required=True)

    run = sub.add_parser("run", help="run goals through a harness")
    run.add_argument("--harness", required=True, help="preset name or command prefix")
    run.add_argument(
        "--harness-config",
        type=Path,
        default=None,
        help="config dir for --harness labmate (default: harness/config)",
    )
    run.add_argument(
        "--model", default=None, help="model name from models.toml (required for --harness labmate)"
    )
    run.add_argument("--goals", required=True, help="comma-separated goal ids, e.g. g1,g3")
    run.add_argument(
        "--trials",
        type=int,
        default=None,
        help="trials per goal (default: each goal's trials in goals.toml)",
    )
    run.add_argument("--out", required=True, type=Path, help="new or empty run directory")
    run.add_argument(
        "--set",
        dest="sets",
        action="append",
        default=[],
        metavar="KEY=VALUE",
        help="config override passed to every labmate trial (repeatable; --harness labmate only)",
    )
    run.add_argument("--plumbing", action="store_true", help="mark run as a plumbing check")
    run.add_argument("--server-info", type=Path, help="JSON file describing the server")
    run.add_argument(
        "--price-per-hour", type=float, default=None, help="hourly price, for cost in summarize"
    )

    mtx = sub.add_parser("matrix", help="run a plan's arms interleaved, trial by trial")
    mtx.add_argument("plan", type=Path, help="plan TOML: model, seed, and [[arm]] entries")
    mtx.add_argument("--runs-dir", required=True, type=Path, help="holds <arm>-<date> run dirs")
    mtx.add_argument("--date", required=True, help="YYYY-MM-DD, part of each run directory name")
    mtx.add_argument(
        "--skip-arm",
        dest="skip_arms",
        action="append",
        default=[],
        metavar="NAME",
        help="repeatable",
    )
    mtx.add_argument("--server-info", type=Path, help="JSON file describing the server")
    mtx.add_argument("--price-per-hour", type=float, default=None)
    mtx.add_argument("--harness-config", type=Path, default=None)

    summ = sub.add_parser("summarize", help="print the per-goal table")
    summ.add_argument("runs", nargs="+", type=Path)

    jdg = sub.add_parser("judge", help="list pending trials, or record a verdict")
    jdg.add_argument("run", type=Path)
    jdg.add_argument("goal", nargs="?")
    jdg.add_argument("trial", nargs="?", type=int)
    jdg.add_argument("verdict", nargs="?", choices=judge.VERDICTS)
    jdg.add_argument("reason", nargs="?", default="")

    jdg.add_argument("--items", help="four 1/0 values for rubric items 1-4, e.g. 1,1,0,1")
    jdg.add_argument("--claims", help="supported/total claim counts, e.g. 9/12")

    bld = sub.add_parser("blind", help="write a blind set of answers and evidence for judges")
    bld.add_argument(
        "out", type=Path, help="new or empty folder; its id map goes to <out>-map.json"
    )
    bld.add_argument("runs", nargs="+", type=Path)
    bld.add_argument("--goal", default="g2")

    unb = sub.add_parser("unblind", help="record a judge's blind verdicts into the runs")
    unb.add_argument("verdicts", type=Path)
    unb.add_argument("map", type=Path)
    unb.add_argument("--judge", required=True, help="judge name, put in each recorded reason")

    eff = sub.add_parser("effects", help="main effects of the 2x2 citation experiment")
    eff.add_argument(
        "runs", nargs=4, type=Path, metavar="RUN", help="on-on, on-off, off-on, off-off"
    )
    eff.add_argument("--goal", default="g2")

    chn = sub.add_parser("churn", help="re-read churn per trial, and the median per run dir")
    chn.add_argument("runs", nargs="+", type=Path)
    chn.add_argument("--goal", default=None, help="only trials of this goal, e.g. e1")
    chn.add_argument("--brief", default="E1_TASK.md", help="the brief file, relative to ws")

    args = parser.parse_args(argv)

    try:
        if args.cmd == "run":
            server_info = json.loads(args.server_info.read_text()) if args.server_info else None
            meta = run_trials(
                harness=args.harness,
                goals=args.goals.split(","),
                trials=args.trials,
                out=args.out,
                model=args.model,
                plumbing=args.plumbing,
                server_info=server_info,
                price_per_hour=args.price_per_hour,
                harness_config=args.harness_config,
                sets=args.sets,
            )
            print(summary_text([args.out]), end="")
            if meta["aborted"]:
                return 1
        elif args.cmd == "matrix":
            server_info = json.loads(args.server_info.read_text()) if args.server_info else None
            metas = run_matrix(
                args.plan,
                args.runs_dir,
                args.date,
                skip_arms=args.skip_arms,
                server_info=server_info,
                price_per_hour=args.price_per_hour,
                harness_config=args.harness_config,
            )
            print(summary_text([args.runs_dir / f"{name}-{args.date}" for name in metas]), end="")
            if any(m["aborted"] for m in metas.values()):
                return 1
        elif args.cmd == "summarize":
            print(summary_text(args.runs), end="")
        elif args.cmd == "judge":
            if args.goal is None:
                for item in judge.pending(args.run):
                    print(json.dumps(item))
            elif args.trial is None or args.verdict is None:
                parser.error('judge needs <goal> <trial> pass|fail "<reason>"')
            else:
                judge.record(
                    args.run,
                    args.goal,
                    args.trial,
                    args.verdict,
                    args.reason,
                    items=_parse_items(args.items),
                    claims=_parse_claims(args.claims),
                )
        elif args.cmd == "blind":
            print(" ".join(blind.blind(args.out, args.runs, args.goal)))
        elif args.cmd == "unblind":
            print(f"recorded {blind.unblind(args.verdicts, args.map, args.judge)} verdicts")
        elif args.cmd == "churn":
            print(churn_text(args.runs, args.goal, args.brief), end="")
        elif args.cmd == "effects":
            print(effects_text(args.runs, args.goal), end="")
    except KeyboardInterrupt:
        # run_trials has already recorded "interrupted" in meta.json; show it and exit nonzero.
        if args.cmd == "run":
            print(summary_text([args.out]), end="")
        return 1
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
