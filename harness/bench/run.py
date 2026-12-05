#!/usr/bin/env python3
"""Labmate harness benchmark CLI: run trials, judge pending answers, summarize runs."""

import argparse
import json
import sys
from pathlib import Path

from labbench import judge
from labbench.runner import run_trials
from labbench.stats import summary_text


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

    summ = sub.add_parser("summarize", help="print the per-goal table")
    summ.add_argument("runs", nargs="+", type=Path)

    jdg = sub.add_parser("judge", help="list pending trials, or record a verdict")
    jdg.add_argument("run", type=Path)
    jdg.add_argument("goal", nargs="?")
    jdg.add_argument("trial", nargs="?", type=int)
    jdg.add_argument("verdict", nargs="?", choices=judge.VERDICTS)
    jdg.add_argument("reason", nargs="?", default="")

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
        elif args.cmd == "summarize":
            print(summary_text(args.runs), end="")
        elif args.cmd == "judge":
            if args.goal is None:
                for item in judge.pending(args.run):
                    print(json.dumps(item))
            elif args.trial is None or args.verdict is None:
                parser.error('judge needs <goal> <trial> pass|fail "<reason>"')
            else:
                judge.record(args.run, args.goal, args.trial, args.verdict, args.reason)
    except KeyboardInterrupt:
        # run_trials has already recorded "interrupted" in meta.json; show it and exit nonzero.
        print(summary_text([args.out]), end="")
        return 1
    except ValueError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
