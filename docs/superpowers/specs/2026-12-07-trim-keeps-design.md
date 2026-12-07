# S3.5: what context trim keeps (design)

Date: 2026-12-07. Approach B, picked by Zach on 2026-12-07 ("B: pin, room, floor"). Builds on decision 010 and the S3 design (`2026-12-04-rust-harness-design.md`).

## Why

The e1 re-measure (decision 010) passed 3/6 with trimming on, and the traces show trim working against the task:
- Stage 1 masks the oldest results first. The brief (`E1_TASK.md`) and the edit target (`copy.rs`) are read at calls 1-2, so they go first: 34% of all masked text, and about a third of the 198 re-reads of a fully masked file.
- The failing trials edited with the brief masked: t4 made 24 of its 25 edits that way, t5 8 of 9, t2 (which changed the tests, against the brief) 3 of 9. The passing trials made 0-2.
- One copy of the files the runs keep going back to is about 27k tokens; the target is 25.8k. Every pass has to mask part of that set, whatever the order, and the model reads it back. Each pass masks 5-16 results.
- Small files are masked and read back 2-5 times a trial to save a few hundred tokens each.
- A stub shows the first 80 characters of the call's arguments. With absolute paths that cuts off before the file name, so no read stub names its file.

## Goals, non-goals, anti-goals

Goals:
- The task's own files are always in view in a current copy.
- A trimmed run stops re-reading what trim masked, and stops editing with the brief out of view.
- One copy of the working files fits after a pass (tested as a config arm, not a default change).

Non-goals (this round):
- A new masking order (option C: stale copies first, then shell and grep output, then reads by least recently touched file). Only if supporting-file churn stays high after this.
- The 16,000-char read cap, the unused symbol tools, prompt changes.
- A pass-rate claim: 6 trials per arm cannot separate.

Anti-goals:
- A kept set big enough to stop trim from freeing room.
- Prompts long enough to bring back overflows or malformed tool-call JSON from the server.
- Any change when `context.enabled = false` (the S2 configuration must stay exact), and any change to runs that never trim (every code goal so far).

## Approaches

- **A. Keep the task's files.** Trim never drops the files the goal names or the run edited. Small, but under the 0.45 target it leaves about 16k tokens for everything else, so the supporting files churn as much or more.
- **B. A, plus room and a floor (picked).** A, a band arm at 0.85/0.55 so one copy of the working files fits after a pass, a floor under which reads are never masked, and stubs that name the file.
- **C. B plus a new masking order** (the independent view's pick). On the e1 traces the order changes little: stale copies are 0.5% of masked text, and with the kept files out, oldest-first is already close to least recently touched. More code, harder to attribute.

Grounding (study in the S3 planning folder, `research-trim-keeps.md`):
- None of DeepSeek, prime-agent or Claude Code keeps task-named or edited files out of pruning.
- Claude Code re-reads up to 5 recently touched files after compacting; a file over 5,000 tokens comes back as a path only.
- DeepSeek's pruner leaves results of 8,192 chars or less alone.
- The Claude API's tool-result clearing can exempt tools by name, not files.

## Design

### 1. Kept files

- **Which:** files the goal names that exist when the goal starts (the same mentions the scope guard uses, resolved in the workspace), then files the run has changed with `write_file` or `edit_file`, most recently changed first.
- **Budget:** at most 30% of the prompt room, measured with the run's estimate. A file that would go over the budget is listed by path only ("not kept: N chars; read it when you need it"), as Claude Code does for files over 5,000 tokens.
- **How kept (controller's call):** at each stage-1 pass, and after a stage-2 summary, the harness reads each kept file from disk and puts its current text in the context note, in `read_file`'s numbered-line format. Trim masks the model's own reads of kept files like any other old result; their stubs say the current text is in the context note. The note replaces the previous note, as today, so one copy of each kept file lives at a time.
  - It skips a kept file when a whole, uncapped read of its current content is among the last `keep_recent` results.
  - Why this over sparing a read in place: the edit target's early reads are stale after the first edit, and most of its later reads are ranged or cut by the 16,000-char cap. A copy from disk is always whole and current. The cost, re-prefilling about 7k tokens at the end of each pass, is small next to the re-reads it replaces.
  - Between passes, an edit makes the note's copy of that file stale. The note says its copies are current as of the note. An edit against stale text fails on its own (the old text no longer matches), as it does today.
- **Read-before-edit:** a file whose current text the note holds counts as read.

### 2. Read floor

Stage 1 never masks a `read_file` or `read_symbol` result under 2,000 chars. Other small results are masked as today: shell and grep output under 2,000 chars adds up to 12k-51k chars a trial (t4: 101 results), and a floor on every tool could leave about 17k tokens trim can never free.

### 3. Stubs name the file

- The workspace prefix is stripped from the arguments a stub shows, so every stub of a file call names the file.
- A read stub shows the workspace-relative path and range: `read_file(engine/crates/core/src/state.rs, lines 200-400)`.

### 4. The band

Config only. Defaults stay `compact_at = 0.70`, `compact_to = 0.45` until the run decides; a sets file gives the 0.85/0.55 arm (trigger about 48.7k, target about 31.5k). Late in a run, ordinary requests already reach 45-50k tokens with no overflow, because each pass waits for growth.

### 5. Config and logging

- `[context]` gains `keep_files = true`, `keep_files_share = 0.30` and `min_read_chars = 2000`. `context.enabled = false` still turns everything off.
- The compaction event gains `kept_files` (path and chars of each kept file, and the ones listed by path only) and `floor_spared` (how many reads the floor kept).

## Measurement

- e1 only, Qwen3.8-27B, one pod, two arms interleaved, 6 trials each: B at 0.70/0.45, and B at 0.85/0.55. The control is the 6 trimmed trials from the last run.
- Per trial: `read_file` calls, re-reads of a fully masked file, reads of a kept file while the note holds it, trim passes, tool calls, edits made with the brief out of view (must be 0), cap hits, overflows, server tool-call parse errors, elapsed time, total and peak prompt tokens.
- A win: median reads at or under 45, no cap hit, no overflow. The pass rate is reported with its interval, without a claim.
- The trace measures (re-reads, masked text by kind, brief in view at edits) go in a committed script under `harness/bench/`, so the decision record cites code, not scratch.
- The pod cost and a hard stop are quoted before any spend.

## Calls I made (check these)

1. Kept files come back from disk in the note at each pass, instead of sparing the model's read in place.
2. The floor covers reads only, not every tool.
3. Budget 30% of the prompt room; goal-named files first, then edited files, most recent first; over budget, path only.
4. Defaults stay 0.70/0.45 until the run decides.
5. The trace-measure script is committed.

## Left to the builder

The note's exact wording (within what section 1 says it holds) and the test layout.
