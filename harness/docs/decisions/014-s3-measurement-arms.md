# 014: How S3 is measured

Date: 2026-12-06

## Question

What does S3's pod run contain? Before the harness study, Zach answered "Plan S3 with g2 fixes": the g2 re-measure is folded into S3's run, after decision 008's list of fixes. S3 also adds the features of decisions 010-013, and e1 runs on a pod model for the first time. S2 cost $1.63 for 2 h 22 min; the spec projected about $5-6.50 for S3.

## Options

**The base**, from the spec plus the g2 call:
- Qwen g1, g3, g4 and g5, 5 trials each, with S3's features on;
- the Qwen g2 2x2: citation prompt rule on or off, crossed with citation guard on or off, 5 trials per cell, the arms interleaved trial by trial;
- Qwen e1, 3 trials;
- then a model swap, and Gemma 4 26B-A4B on g1-g5, 5 trials each, S3 on.

The planning projection for the base is 2.8-4.5 pod hours: $1.93-3.11 at $0.69/h, or $3.05-4.91 at $1.09/h. e1's 45-minute cap is most of the spread.

**Optional arms**, any or none:

| Arm | Trials | Added pod hours | Added cost at $0.69/h | at $1.09/h |
|---|---|---|---|---|
| `s3-qwen-s2config`: the S2 configuration (`bench/plans/s2-config.sets`) on g1, g3, g4, g5 and e1 | 20 + 3 e1 | about 0.7-2.45 (the 20 code trials about 12 min, e1 0.5-2.25 h) | $0.48-1.69 | $0.76-2.67 |
| Gemma's g2 2x2: `s3-gemma-g2-rule-only`, `s3-gemma-g2-guard-only`, `s3-gemma-g2-neither` (the fourth cell is `s3-gemma-on`'s g2) | 15 | about 1 | about $0.69 | about $1.09 |

With both optional arms, the run is about 4.5-7.95 pod hours: $3.11-5.49 at $0.69/h, or $4.91-8.67 at $1.09/h.

`s3-qwen-s2config` does two jobs. It is a same-day S2 baseline for the code goals, so S3 isn't compared against numbers from a different day; its g1 trials are also the scope-check-off control for decision 012. And it runs e1 with S3's features off. Without it, nothing says whether S3's features helped e1, the goal S3 exists for.

## What the three harnesses do

The harness study: Sonnet 5.5 read the DeepSeek harness and prime-agent, and a docs reader covered Claude Code from its public docs.

None has an agent-quality evaluation setup: DeepSeek's `BENCHMARK.md` points to an SDK doc and its `benchmarks/` folder holds UI and performance benchmarks; prime-agent has no evals folder. The harness study doesn't bear on this call.

## Pick

The base arms above, as Zach's "Plan S3 with g2 fixes". Which optional arms run is Zach's choice at the go for the pod run, made with the cost projection and a hard stop. Nothing in this plan rents a pod.

The controller's pick, before and after the harness study: the base plus e1 with S3 off and a same-day S2 baseline, not Gemma's g2 2x2.

The first independent view (Fable 5.2, before the study, blind to the controller's pick) chose the base plus e1 with S3 off plus a same-day baseline, and no Gemma g2 2x2:
- e1 off, because S3 exists for e1; run the on arm first, and if all three on trials fail at the cap, skip the off arm (0/3 against 0/3 says nothing) and save up to 2.25 h;
- the baseline, because about $0.15-0.25 removes the day-to-day confound and doubles the g1 scope evidence;
- no Gemma 2x2: its "both on" cell is already in the base, and 15 more judged answers stretch a judging process whose first two judges agreed on 6 of 9.

Its counter-argument: e1 at 3 trials per arm only reads 0/3 against 3/3, and the off arm bundles three features. A home IP can be rate-limited too.

The second independent view (Opus 5.5, after the study, also blind) chose:
- e1 with S3 off, alternating with the on trials: 3 against 3 is weak, but a floor or ceiling result still says something;
- the same-day baseline, at $0.25 at most, whose g1 is the scope-check-off control;
- Gemma's g2 2x2 last in the queue, only if search stayed healthy, and the first thing dropped if time runs short.

It noted that no harness has evaluation infrastructure, so these were its own measurement calls.

Built (Tasks 10-14 and 16):
- **`run.py matrix`** (Task 11) runs a plan's arms interleaved trial by trial, in an order shuffled per trial from the plan's seed, so a mid-run failure hits every arm alike. A plan holds one model, so S3 has two: `bench/plans/s3-qwen.toml` (e1 is its last goal) and `bench/plans/s3-gemma.toml` (g2 is its last goal, so the optional 2x2 runs last). An optional arm is left out with `--skip-arm <name>`.
- Because `s3-qwen-s2config`'s e1 trials interleave with `s3-qwen-on`'s, the first view's early skip of the off arm would mean stopping the run by hand.
- **`s2-config.sets`** switches off the context budget, read-before-edit, the scope check, the failure markers and the symbol tools, and sets `tool_output_max_chars` to 16,000, so `shell` keeps the head and tail of each stream as in S2. A Rust test checks that it restores S2's tools, guards and prompt rule, and that every plan arm's settings load.
- **g2:** a search health check before each trial (Task 10); graded verdicts with rubric items and the share of supported claims (Task 12); blind judging from the repo (Task 13); and `run.py effects`, which reads the 2x2 as main effects with bootstrap intervals, not cell by cell (Task 12).
- **e1:** its own limits (`max_iterations=150`, `shell_timeout_s=600`, the first view's top risk), the cargo environment, and `make_e1.py verify` (Task 14).
- **Unchanged benchmark rules:** 5 trials per goal (3 for e1), a fresh process and fresh fixtures for every trial, and caps of 600 s per goal and 2,700 s for e1.

## Measurement

What S3 will show: per-goal pass rates with Wilson intervals for every arm that runs, the g2 main effects (pass rate and supported share), and the pod hours and cost against this projection.

Measurement: pending the S3 run.
