# 008: How S2 is measured

Date: 2026-12-05

## Question

Qwen is already 5/5 on g1, g3, g4 and g5, so guards can only show a gain on g2 or on a weaker model. How should S2 be measured? S1 took 19 min for $0.28.

## Options

- **Qwen + Gemma + g2 split.** Qwen g1-g5 with guards on; Gemma 4 26B-A4B g1-g5 with guards off and on, pulled forward from S3; Qwen g2-only with the prompt rule and the guard each on and off. About 2 pod-hours, about $1.40-2.20.
- **Qwen + Gemma off/on.** About 1.5 h. If g2 improves, you cannot tell why.
- **As specced: Qwen only.** About 30 min. Likely shows a change on g2 only.

## Pick

"Qwen + Gemma + g2 split (Recommended)", by Zach, 2026-12-05.

The independent subagent (Fable 5.2, blind to the controller's pick) proposed exactly this: Gemma off/on plus a Qwen g2-only 2x2.

Its counter-argument:
- it pulls Gemma forward from the spec's S3 schedule;
- Gemma may fail for reasons unrelated to guards (tool-call format), which muddies the off/on comparison;
- at n=5 only large effects (0/5 vs 4/5) are readable.

The six arms are listed in the README. The fourth cell of the g2 2x2 is the g2 row of `s2-qwen-on`.

## Measurement

Pending the S2 run.
