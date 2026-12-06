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

What S3 will show: trials that compacted (the `compactions` column) and at which stage, any `blocked: context window full` ending, any overflow retry, and e1 with and without S3's features if the `s3-qwen-s2config` arm runs.

Measurement: pending the S3 run.
