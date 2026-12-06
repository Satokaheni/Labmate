# 007: Citations prompt rule and guard

Date: 2026-12-05

## Question

g2 went 0/5 in S1, judged by an Opus subagent. Every answer left whole groups of claims uncited (rubric item 2). All answers used fetched sources, none fabricated a source, and there were 2 misattributions. The spec's research guard only refuses when nothing was fetched, which never happened. What should S2 add?

## Options

- **Prompt rule + guard.** A system-prompt line asking for a source URL per finding, plus a guard that refuses `finish` once if the answer cites fewer than 2 URLs the run actually fetched or saw. It applies to any run that fetched or saw a URL with a path, research goal or not. Each has its own switch.
- **Guard as specced only.**
- **Prompt rule only.**

## Pick

"Prompt rule + guard (Recommended)", by Zach, 2026-12-05.

The independent subagent (Fable 5.2, blind to the controller's pick) chose both, with the prompt rule behind its own switch, which is how it was built.

Its counter-argument:
- the guard checks "at least 2 fetched URLs", but the rubric item that failed is "each claim tied to a source", so a run can pass the guard and still fail the judge;
- shipping both means you cannot say which one lifted g2 without extra runs. The g2 2x2 in decision 008 answers that.

### The URL check

Both the controller and the independent view said yes to counting bare links like `arxiv.org/abs/...`, and no to arXiv ids, because the criterion says URLs. In S1, trial 3 cited three bare links and trial 2 cited arXiv ids. The check as first written counted 0 for both. Widening it flips no S1 result, since the judge failed all five trials on content.

Built (task 5, plus controller rulings; task 8 built the widened bench check):
- the guard applies only when the run saw at least one usable URL (one with a path);
- prefix matches count only at a path-segment boundary;
- each guard keeps its own refusal count.

## Measurement

S2 run, 2026-12-05. g2 answers were graded blind by Opus judges using `bench/rubrics/g2.md` and S1's reading of it. Two judges each graded a random half. A cross-check had each grade some of the other's; disputed trials went to a third judge, and the majority decided.

- **Prompt rule + guard** (`s2-qwen-on`):
  - 0/5. Every answer cited 5 to 15 full URLs. S1's answers cited none; one listed three bare links and another five arXiv ids. The guard refused once in the 5 trials.
  - Two of the five failed narrowly, each on one uncited premise inside the recommendation. One of the three judges passed both.
  - Every other failure was rubric item 2: a claim with no source, or a source that does not say it.
  - No answer made up a source.
- **Prompt rule only** (`s2-qwen-g2-rule-only`): 0/5, with search working in t1-t3 and nearly working in t4-t5.
- **Guard only and neither:** invalid. The pod's search backend stopped returning results partway through the run (decision 008).

So this run cannot separate the rule from the guard. What it does show:
- Together, the two moved Qwen from whole uncited sections (S1) to near misses, without a single pass.
- Every rule-plus-guard answer satisfied the guard's "cites 2 or more seen URLs" check, and the judges still failed them all. This is the independent view's point: the guard checks how many sources are cited, while the rubric checks whether each claim is supported.
