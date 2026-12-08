# 010: Staying under the context window: trim first, summary backstop

Date: 2026-12-06

## Question

In S2, four Qwen g2 trials with broken search ended `model_error`, with requests of 65.9k-73.8k tokens against the 65,536-token slot (decision 008). Nothing in the harness kept a run under the window. S3 is the context stage, and e1 (one function in a 51k-line engine) is the goal it exists for. How should a run stay under the window on a 27B 4-bit model at 65k?

What shapes the answer:
- tool results are capped at 16,000 chars before they enter history, and reasoning is not sent back, so history is mostly tool results;
- llama.cpp reuses the KV cache for an unchanged prompt prefix, and rewriting an early message forces a re-prefill from that point;
- the largest request in the 2026-12-04 round was about 22k tokens, and with search working no S1 or S2 trial overflowed.

## Options

- **A. Masking.** Above a threshold, the oldest tool-result bodies become one-line stubs, the most recent stay whole, and the harness adds a note (files changed, last test, URLs). No model call.
- **B. Model-written summary.** One extra model call summarizes the run; history becomes system prompt, goal, summary and the last few turns.
- **C. Both, masking first.** A summary only when masking can't get under the threshold.

Published evidence: Lindenbauer et al., "The Complexity Trap" (JetBrains Research, NeurIPS 2025 DL4C workshop, arXiv 2508.21433). On SWE-bench Verified, masking old observations roughly halved cost against the raw agent and matched or slightly beat LLM summarization on solve rate; a hybrid cut cost a further 7-11%. Coding tasks only.

## What the three harnesses do

The harness study: Sonnet 5.5 read the DeepSeek harness and prime-agent, and a docs reader covered Claude Code from its public docs.

- **DeepSeek harness: C, in that order.**
  - Results over 12,500 tokens are cut to head and tail on entry (`bundle/base/cordis.patch.yml:436-440`).
  - When compaction triggers, a pruner first cuts old results over 8,192 chars to head and tail, with no model call. If that is enough, the summary is skipped (`compaction/compaction-basic/README.md:93`).
  - The summary request replays the exact prefix plus one instruction, so the KV cache covers all but the instruction (`summarizer.ts:35-70`). It fills a fixed eight-section template.
  - On a server overflow error it does one maximal reduction and retries once (README:121).
  - Its default headroom switches automatic compaction off at a 65k window (`compaction/compaction-basic/src/config.ts:181-190`), so its numbers don't transfer.
- **prime-agent: B.**
  - The trigger reserves the output budget (`crates/pa-core/src/session_engine/compaction.rs:169-190`).
  - Whole old turns become one model summary with a fixed template (Goal, Constraints, Progress, Outstanding Work, Key Decisions, Next Steps, Critical Context). About 20k tokens of recent messages are kept, and a cut never lands on a tool result.
  - On llama.cpp's "exceeds the available context size" it compacts once and retries the turn once (`crates/pa-ai/src/utils_inner/overflow.rs:22`, `crates/pa-daemon/src/overflow_compaction.rs`).
- **Claude Code: B.**
  - It compacts near a 200K-token threshold, then re-reads up to five recently touched files (https://code.claude.com/docs/en/context-window.md).
  - The Claude API's context editing clears old tool results by rule: a trigger, keep the last 3, clear at least N (https://platform.claude.com/docs/en/build-with-claude/context-editing.md).
  - Anthropic's engineering blog calls clearing tool results "one of the safest lightest touch forms of compaction" (https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents).
- **Sources:** none of the three keeps a list of sources once page text is gone. g2 needs one.

## Pick

"Trim first, summary backstop", by Zach, 2026-12-06. This is DeepSeek's order (C).

The controller's pick was A before the harness study and C after it, because every working harness keeps a summary stage as its backstop.

The first independent view (Fable 5.2, before the study, blind to the controller's pick) chose A:
- mask in batches (trigger about 45k, down to about 30k), so the cache is rebuilt once or twice per run, not every turn;
- the note carries files changed, the last test result and each fetched URL's title;
- if the prompt still can't fit, end `blocked` with an honest reason.

Its counter-argument: g2 fails on claim-level support. The masked pages are the evidence, and a summary could keep claim-to-source notes that a stub can't. The paper covers coding only.

The second independent view (Opus 5.5, after the study, also blind) chose C in DeepSeek's order:
- stage 1 at about 40k, down to about 25k, keeping the last 3 results;
- a note with a source list taken from the citation guard's seen URLs;
- a masked read counts as unread (Claude Code re-reads files after compacting);
- stage 2 only if stage 1 isn't enough, replaying the prefix as DeepSeek does;
- on an overflow error, compact once and retry once.

Its counter-argument: stage 2 may never fire in the benchmark, so no run measures it. Masking alone is simpler, and it is what the paper supports.

Built (Tasks 5 and 6, plus controller rulings):
- `[context]` in `harness.toml`. The prompt room is `context_window - max_tokens` (57,344 for Qwen and Gemma). Stage 1 starts at `compact_at = 0.70` of it (about 40.1k) and trims to `compact_to = 0.45` (about 25.8k), keeping the last `keep_recent = 3` results whole.
- The estimate is the server's last reported prompt tokens plus a tokens-per-char ratio for what was added since. Reasoning that is never sent isn't counted.
- **Stage 1:**
  - stubs the oldest results, and shrinks long strings in old tool-call arguments (a whole file in `write_file`);
  - never removes a message, so every tool call keeps its result;
  - adds a `[context note]`: files changed, the last test run, and the sources seen (URL and title);
  - a masked read stops counting for read-before-edit, unless a later read of that file is still visible.
- After a pass, the next one waits until the estimate has grown by the gap between trigger and target.
- **Stage 2** runs only if stage 1 leaves the run above the trigger:
  - one request: the untrimmed history when it fits, so the cached prefix is reused, plus `prompts/summary.md`;
  - the template: Goal, Files changed, Tests, Sources (`URL — what it supports`), Done so far, Next step; at most 600 words;
  - the call uses `summary_budget` (0 in `models.toml`) and `context.summary_max_tokens = 2048`;
  - the reply is appended to the goal message and replaces everything up to the kept turns.
  - a reply with no text, or a summary no shorter (in chars) than the messages it would replace, is not applied: the pass logs `applied: false`, the run goes on, and the next pass waits for growth as after any other;
  - when the instruction joins a trailing user message (a nudge or a refusal), it starts with `Before that: `.
- **An overflow error** compacts (stage 1 forced, then stage 2 if needed) and retries the turn once. A second overflow ends `blocked`.
- **`context.enabled = false`** restores S2 exactly: history is sent unchanged, nothing is estimated, and an overflow is a `model_error`.

## Measurement

S3 run, 2026-12-06 (Qwen3.8-27B: arms `s3-qwen-on` and `s3-qwen-s2config` at 7a46574, 3 e1 trials each, interleaved; one RTX A6000, 65,536-token slot).

- **e1: S3 on 2/3 [0.21, 0.94], S2 config 0/3 [0.00, 0.56].** The intervals overlap, so at n=3 this does not separate.
  - All three S2-config trials ended `model_error`. t1 and t2 were context overflows: requests of 65,622 and 66,376 tokens against the 65,536-token slot.
  - S3 on: t1 passed (901 s, 47 calls, 3 trims) and t3 passed (491 s, 36 calls, 1 trim). t2 ended `blocked` on the loop guard (below). No S3 trial ended on an overflow.
  - The arm bundles all of S3's features, but the traces point at the context budget: two S2-config trials ended on the overflow it exists to prevent, and the symbol tools were never called.
- **Trim passes (stage 1):**
  - e1: 6 in `s3-qwen-on` (3 in t1, 1 in t3, 2 in t2);
  - g2, second search regime (decision 013): 7, 7, 10 and 2 (rule and guard on, rule only, guard only, neither);
  - g2, first regime: 4 in `s3-qwen-on`, all in its invalid t3, and 1 in guard-only t1;
  - none in any code goal, and none in Gemma's arm.
- **Stage 2,** the model-written summary, never fired on Qwen or Gemma: every trim got the run under the trigger. As the second independent view expected, the backstop is still unmeasured.

**The loop-guard bug** (the final review's parked Minor 3). In e1 t2, two trims masked 17 file reads. A masked read stops counting for read-before-edit, and the stub tells the model to read the file again. Qwen did, and the loop guard counted the identical re-reads: 3 nudges, then a stop at the fourth read, before any edit. The same bug ended the second regime's guard-only g2 t1 (re-fetches after a trim). Its rule-only t1 was a genuine loop: a repeated failing fetch before any trim. The bug ended one of the three S3 e1 trials and one of the five guard-only g2 trials, and both failed.

**First follow-up for S3.5 / S4:** the loop guard must not count a re-read whose earlier result was masked by a trim. Then re-measure e1 and g2. *Done:* b557c9a (see the re-measure below); g2 was not re-measured, since the bug stopped 1 of its 20 trials.

Reading: two of the S2 configuration's three e1 trials ran out of window; S3's ran out in none and passed twice. Its one miss was the interaction of two S3 features, trimming and the loop guard, not the window. n=3 cannot separate 2/3 from 0/3.

### Re-measure after the loop-guard fix (2026-12-06 to 07)

Fix b557c9a: the loop guard forgets a call when trim masks its result or a summary replaces it, so only calls still in view count. e1 only, Qwen3.8-27B, plans `bench/plans/s3fix-e1.toml` (7 S3-on and 7 S2-config trials, interleaved, seed 2) and `s3fix-e1-extra.toml` (3 more S3-on), at 8f2ab0e. One NVIDIA L40 ($0.82/h; the create script tries the L40 before the A6000), 65,536-token slot. To stay inside the approved cost cap, a cutoff stopped the run between trials before S3-on t7, so the extra plan never ran: 6 S3-on and 7 S2-config trials. 3 h 22 min, about $2.79.

- **e1: S3 on 3/6 [0.19, 0.81]; S2 config 2/7 [0.08, 0.64], or 2/10 [0.06, 0.51] pooled with the first run's three (RTX A6000).** One-sided Fisher p = 0.24 against the pooled arm and 0.41 against this pod's seven. It does not separate. The first run's 2/3 is pre-fix and stays separate.
- **S2 config can pass e1 when it fits:** t2 and t4 passed in 403 and 504 s. Its five `model_error` trials were three context overflows (65,949 to 67,655 tokens) and two server-side failures to parse Qwen's tool-call arguments as JSON (HTTP 500 after 3 attempts).
- **S3 on, with the fix:** the loop guard nudged twice and stopped nothing. Every trial trimmed (8 to 16 passes), and stage 2 fired for the first time, once in each of 4 trials. Two trials (t4, t5) used up the 150-call budget; one (t2) finished but failed the check. The verification guard refused 6 unverified "done" answers.
- **The cost of the fix: re-reading.** With nothing stopping them, S3 trials re-read masked files: 52 to 105 `read_file` calls per trial, 35 to 58 of them distinct, and 116 to 170 tool calls in all (36 to 65 before the fix). Median 1,811 s and 4.6M tokens per trial, against 453 s and 1.3M for S2 config.

Reading: the fix removed the false stops, but S3's e1 advantage is not established. Trimming trades the S2 configuration's overflow for a re-read churn that ends on the iteration cap in 2 of 6 trials. The next question for S3.5 is what trim keeps: the e1 brief and the file being edited are masked and read again many times (the final review's Minor 4 already suggested sparing reads of goal-named files).

**S3.5 follow-up:** what trim keeps (the task's files in the note, a read floor, stubs that name the file) is decision [016](016-trim-keeps-task-files.md): e1 5/6 at the default band, with median re-reads down from 80.5 to 21.5.
