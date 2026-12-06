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

S2 run, 2026-12-05: all six arms ran one after another on one pod (RTX A6000, $0.69/h) from 18:21 to 20:06 CST. The pod was up for 2 h 22 min and cost $1.63, inside the $1.40-2.20 projection. Code goals (g1, g3, g4, g5) are valid in every arm; results are in the README and decision 006.

**The g2 measurement broke.** The pod's SearXNG stopped returning results about 40 minutes in, probably because its upstream engines rate-limited the pod's IP. This could not be checked once the pod was gone.

Empty `web_search` results per g2 trial:

| Arm | Empty results |
|---|---|
| `s2-qwen-on` | none (0 of 27 searches) |
| `s2-qwen-g2-rule-only` | 1 of 6 searches each, in t4 and t5 |
| `s2-qwen-g2-guard-only` | all, or nearly all, in every trial |
| `s2-qwen-g2-neither` | all |
| both Gemma arms | all |

`web_search` returned the empty result as a normal "no results", so neither the model nor the bench could tell the backend was down. The guard-only, neither and Gemma g2 cells measure the outage, not the model. Gemma's g2 trials were not judged.

**A context overflow.** Four of the broken-search Qwen g2 trials ended `model_error` with a request of 65.9k-73.8k tokens against the 65,536-token slot. The harness does not keep a research run under the model's context window. The runner's context-overflow exception kept those arms going.

**Judging.** Agreement between the first two judges was 6 of 9 on the trials both read. All 3 disagreements were near misses that one judge passed and the other failed, and a third judge settled each one as a fail.

**Before g2 is measured again:**
- `web_search` reports a backend failure (no results plus unresponsive engines) as an error.
- A search health check runs before each g2 trial.
- Arms run interleaved, trial by trial, so a mid-run failure hits every arm alike.
- The harness keeps a research run under the context window.
- g2 gets a graded measure next to pass/fail: per-item results and the share of claims with a supporting citation. At n=5, 0/5 against 0/5 cannot show the change from whole uncited sections to one uncited premise.

When and how to re-measure is Zach's call.
