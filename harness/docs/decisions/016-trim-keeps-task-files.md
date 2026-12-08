# 016: What trim keeps: the task's files, a read floor, stubs that name the file

Date: 2026-12-07 to 08

## Question

After the loop-guard fix, the e1 re-measure (decision [010](010-context-trim-then-summary.md)) passed 3/6 with trimming on. The traces showed trim working against the task:

- Stage 1 masks the oldest results first. The brief (`E1_TASK.md`) and the edit target (`copy.rs`) are read at calls 1-2, so they went first: 34% of all masked text, and about a third of the re-reads of a fully masked file.
- The failing trials edited with the brief masked: t4 made 24 of its 25 edits that way, t5 8 of 9, and t2 (which changed the tests, against the brief) 3 of 9. The passing trials made 0-2.
- Small files were masked and read back 2-5 times a trial, each saving a few hundred tokens.
- No read stub named its file: the 80-char argument preview ended inside the absolute path.

What should stage 1 spare?

## What the three harnesses do

Full study: `.superpowers/sdd/2026-12-06-rust-harness-s3/planning/research-trim-keeps.md` (gitignored), read-only.

- None of DeepSeek, prime-agent or Claude Code spares task-named or edited files from pruning.
- Claude Code re-reads up to five recently touched files after compacting; a file over 5,000 tokens comes back as a path only (https://code.claude.com/docs/en/context-window.md).
- The Claude API's tool-result clearing can exempt tools by name (`exclude_tools`), not files.
- DeepSeek's pruner leaves results of 8,192 chars or less alone.
- prime-agent carries read and modified file lists in its summary. Nobody drops superseded reads.

## Options and pick

- **A.** Keep the task's files: never mask the latest read of a goal-named or edited file.
- **B.** A, plus a band arm at 0.85/0.55 so one copy of the working files fits after a pass, plus a floor under which reads are never masked, plus stubs that name the file.
- **C.** B, plus a new masking order: stale copies, then shell and grep output, then reads by least recently touched file.

**Pick: B**, by Zach, 2026-12-07 ("B: pin, room, floor").
- The controller wrote down A before the study and the independent view, then moved to B on the brief-out-of-view evidence and a measured working set of about 27k tokens against the 25.8k target.
- The independent view (Fable 5.2, blind to the controller's pick) chose C. It caught a path bug in the controller's own measure (goal-named files are 34% of masked text, not 11%).

## Built

Spec `docs/superpowers/specs/2026-12-07-trim-keeps-design.md`, plan `docs/superpowers/plans/2026-12-07-rust-harness-s3-5.md`, commits b8d0431..36629ea.

- **Kept files** (`lm-core/src/keep.rs`):
  - the files the goal names that exist at the start, then files the run changed, most recent first;
  - capped at `keep_files_share` (0.30) of the prompt room; a file over the budget is listed by path only.
  - At each stage-1 pass and after an applied stage-2 summary, the harness reads them from disk and puts their current text in the context note, in `read_file`'s numbered format. The model's own reads of them are masked like any other result, and their stubs point at the note. The note copy counts as read for read-before-edit.
- **Read floor:** a `read_file` or `read_symbol` result under `min_read_chars` (2,000) is never masked, unless its file is kept.
- **Stubs** name the workspace-relative file and line range.
- **Logging:** trim events log the pass target, the kept and listed files and the floor count.
- **Bench:** `bench/run.py churn` measures re-reads (after a mask, after a summary, of a kept file current or stale), passes, masked text by kind, edits with the brief out of view, and prompt peaks.
- **Defaults:** `compact_at` 0.70 and `compact_to` 0.45 are unchanged. `bench/plans/band-85-55.sets` is the band arm.
- **Review:** each task was reviewed, then the whole branch (Opus). Task 3 needed one fix round: retiring the old note before every pass broke the summary's reuse of the cached prompt when the prompt was over the room, and the guarding test had been weakened. The final fix wave settled the churn measures before any data existed.

## Measurement

2026-12-08, Qwen3.8-27B UD-Q4_K_M, plan `bench/plans/s35-e1.toml` (2 arms x 6 e1 trials, interleaved, seed 3) at 36629ea.
- **Pod:** one NVIDIA L40S ($1.09/h; the L40 and A6000 were out of stock), llama.cpp b12942, 65,536-token slot.
- **Run:** 11:18 to 14:16 CST. The pod was up 3 h 1 min, about $3.43.
- **Control:** the six S3-on trials of the loop-guard re-measure (decision 010).

| Arm | e1 | Median reads | Re-reads after a mask | Tool calls | Trim passes | Summaries | Cap hits | Median s | Median tokens |
|---|---|---|---|---|---|---|---|---|---|
| S3.5, 0.70/0.45 (`s35-qwen-keep`) | 5/6 [0.44, 0.97] | 21.5 | 4.5 | 49.5 | 2 | 0 (fired in 2 trials) | 1 | 425 | 1.09M |
| S3.5, 0.85/0.55 (`s35-qwen-keep-band`) | 4/6 [0.30, 0.90] | 45 | 9.5 | 141 | 6 | 0 (fired in 2) | 2 | 658 | 3.36M |
| S3 control (`s3fix-qwen-on`) | 3/6 [0.19, 0.81] | 80.5 | 34.5 | 162.5 | 12 | 1 (fired in 4) | 2 | 1,811 | 4.6M |

- **No edit in either S3.5 arm was made with the brief out of view.** The control's median was 2.5, and up to 24 in a trial.
- **Kept-file re-reads were few:**
  - medians: 1 current and 1.5 stale at 0.70/0.45; 2.5 current and 2 stale at 0.85/0.55;
  - "stale" means a re-read of a file edited since the last note, which the note asks for.
- **No overflow** in either arm. Prompt peaks: median 39.8k at 0.70/0.45, 53.2k at 0.85/0.55.
- **The cap hits:**
  - 0.70/0.45 t4 made 39 edits;
  - 0.85/0.55 t1 made 80 shell calls, varied `cargo test` diagnostics;
  - 0.85/0.55 t2 made 74 reads and 50 shell calls.
  - None was a repeat loop.
- **Pass rates:** every interval overlaps, so no win is claimed by this README's rule.
  - 0.70/0.45 against the S3 control: one-sided Fisher p = 0.27.
  - 0.70/0.45 against the S2 configuration pooled (2/10 [0.06, 0.51]): p = 0.024, but the intervals still overlap.
- **Confounds:**
  - The control and the S2-config arm ran on an L40 and an A6000, before the S2.5 merge (7f3e10f) and on seed 2. So time is not comparable across these rows.
  - Calls, reads and tokens do not depend on the GPU.

## Reading

- Keeping the task's files removed the failure the traces pointed at: no S3.5 run edited without the brief.
- Re-reads fell from a median of 80.5 to 21.5, tool calls from 162.5 to 49.5, and tokens from 4.6M to 1.09M, at the default band.
- The 0.70/0.45 arm costs about what the S2 configuration costs (its median was 453 s and 1.3M tokens, and its passing trials took 403-504 s), without its overflows.
- The final review expected stage 2 to fire in most default-band trials, because the kept note sits on top of what trim cannot mask. It fired in 2 of 6. Passes ending above target had a median of 0.5.
- The wider band did worse on every churn measure. A higher trigger lets more tool results pile up between passes, so each pass masks more (median 47k chars of kept-file copies and 146k of other reads, against 22k and 99k), and the model reads more back.
- **Defaults stay at 0.70/0.45** with kept files, the floor and the new stubs on.

## Follow-ups

- Strip the workspace path from old tool-call arguments. It is 122 chars per path, and 28-56% of argument chars late in a run.
- Deferred minors from the reviews:
  - a stale stub pointer after a kept file leaves the note;
  - lexical versus symlink paths in `KeptFiles`;
  - summary-call usage counted in `churn`'s prompt totals.
