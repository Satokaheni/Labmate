# Labmate's new harness, in Rust: design

Status: draft, awaiting Zach's approval (2026-12-04).
Branch `labmate-rs`, worktree `.claude/worktrees/labmate-rs`, cut from `fix/web-search-routing-codebase` at 221c9b8.

"(my call)" marks a choice I made that Zach hasn't confirmed. Everything else he decided or said.

## Why

Labmate is a hobby and a portfolio piece. In practice Zach keeps using Claude for real work. Labmate is where he learns:
- how agent harnesses are designed;
- their pitfalls;
- the decisions behind them;
- what open-source models can actually do.

His words: "it's more about learning for me all the designs and pitfalls and decisions and learning what open source models can do", and "Mainly this just looks really good on a resume".

He also said "my first pass on the design probably wasn't that great". The old harness's rules (its `CLAUDE.md`) no longer bind. He chose a new harness from scratch, written in Rust. He chose Rust over TypeScript after weighing the downsides of each.

Roles: I build it. Zach makes the calls. Every design decision with real options goes to him with the trade-offs and my pick.

## What success looks like

- Zach can explain every piece of the harness and what it is worth on open models, because each piece was measured when it went in.
- A public-facing result:
  - a README with a benchmark table (each stage, per model);
  - a decision log;
  - an honest account of what failed.
- **The new harness is measured on its own, stage against stage.** The old harness isn't benchmarked (Zach: "Lets just focus on the new one").
  - The 2026-12-03/04 model-round numbers are cited in the README as context only, labelled as a different harness and not a controlled comparison.
- **Each stage, my criteria:**
  - **No regressions:** no goal drops by 2 or more passes out of 5 against the previous stage.
  - **Headroom:** a stage counts as worth keeping if it lifts a goal's pass count, or cuts median wall time or tokens per passing trial with a bootstrap 95% interval that excludes zero.
  - **The end state passes g4 and e1,** the two goals the round showed are hardest.
- **Gemma 4 26B-A4B as the second model.** Its weaker results leave room to show gains.
- **The README:**
  - reports per-goal results with intervals, stage by stage;
  - claims a difference only where the intervals separate.
- **It can do a Rust game-engine coding task** (e1) on a local model, or the log says exactly why not.

## Goals

1. **A harness written in Rust and built in stages.** Each stage adds one capability and ends with a benchmark run and a decision-log entry.
2. **A fixed benchmark** that runs the same goals against any harness and any model, with enough trials to tell results apart.
3. **A decision log.** Each entry records:
   - the question;
   - the options;
   - Zach's pick;
   - the numbers before and after.
4. **Labmate's jobs**:
   - fix bugs in research code;
   - find and summarise papers and give recommendations;
   - write a LaTeX paper skeleton.
   - **New:** game-AI coding and experiments, meaning:
     - executing written plan tasks in a large multi-language repo (the Rust game engine);
     - running and watching long jobs (builds, training runs).
5. **Model-neutral.** Any model behind an OpenAI-compatible server. Per-model settings live in a config table, not in code.
6. **Runs where Labmate runs:**
   - on a rented GPU pod for the model (benchmarks);
   - a single binary on Mac and Windows, including CPU-only Windows machines for local use.

## Non-goals

- Replacing Claude for Zach's real work.
- A GUI in this design. The CLI comes first. A Tauri app reusing the React UI is later and gets its own design.
- Multi-user or networked deployment. The old WebSocket gateway, auth and LangGraph layer are not carried over.
- Porting every old skill. A skill comes back only when a benchmark goal needs it.
- Copying code from prime-agent or the DeepSeek harness. Ideas only. Both clones are read-only and never run.
- Benchmarking or changing the old Python harness (Zach, 2026-12-04). It stays in the repo as it is.

## Anti-goals (failure even if it "works")

- **A feature added because another harness has it,** with no measurement.
- **Token waste:** calls, retries or prompt bulk that don't change outcomes. Zach's anti-example is Copilot CLI.
- **Claiming success that didn't happen:** "fixed, tests pass" with no passing run.
- **Designs that only work on frontier models** and fail on a 27B local one.
- **Unbounded spend:** every pod run has a projected cost and a hard stop first.

## Constraints

- **Rust**, stable toolchain, a Cargo workspace. One binary named `labmate`.
- **The model:** a llama.cpp `llama-server` (OpenAI-compatible chat completions with tool calling). It runs on the pod and is reached through an SSH tunnel.
  - Primary benchmark model: Qwen3.8-27B UD-Q4_K_M.
  - Second: Gemma 4 26B-A4B, the likely local CPU candidate.
- **Every model request sets an explicit thinking budget and `max_tokens`.** This is measured, not inherited: on llama.cpp an unset budget means unlimited thinking. That is how the old `test-gen` skill timed out on every Qwen trial on 2026-12-04.
- **Windows:** child processes run in a Job Object, so a whole process tree dies on cancel. Mac/Linux use process groups.
- **Server settings, fixed for every stage** (my call). S6 varies one setting at a time from this base.
  - llama.cpp b12942, pinned;
  - `--parallel 2` with 65,536 tokens per slot (`--ctx-size 131072`);
  - KV cache `q8_0`;
  - `-fa on`, `--swa-full`, `--jinja`;
  - a 48 GB pod (L40 class, $0.69-1.09/h).
- **Spend:** see "Run matrix and spend" below. The projected cost and a hard stop are stated before each run.

## Approaches considered

| | What | Trade-off | Picked |
|---|---|---|---|
| A | New harness, built in measured stages; the old one left as it is | Most building; no controlled old-vs-new comparison | **Yes (Zach)** |
| B | Fix the old harness in place | Fastest to better scores; teaches patching more than design; keeps the old complexity | No |
| C | Fork prime-agent or the DeepSeek harness | Features on day one; alpha code that fits a 27B model poorly; learning someone else's design | No |

**Language: Rust over TypeScript (Zach).**
- Rust: single-binary install; strong process control for long jobs; one core for the later CLI and Tauri app; resume value.
- Costs accepted: slower iteration and a thinner AI-library ecosystem. Mitigated by keeping experiments in config.
- Python (the old backend) was mentioned and not chosen.

## The design

### Shape (my call)

A Cargo workspace in a new top-level `harness/` folder of the Labmate repo:

| Crate | Job |
|---|---|
| `lm-model` | OpenAI-compatible client: streaming (SSE), cancel, retries, per-model settings |
| `lm-core` | The agent loop, budgets, guards, the event types |
| `lm-tools` | Built-in tools |
| `lm-jobs` | Background processes, watches, the inbox (stage 4) |
| `lm-store` | SQLite event log and sessions |
| `lm-mcp` | MCP client, stdio (stage 5) |
| `lm-cli` | The `labmate` binary |

- Libraries (my call): `tokio`, `reqwest`, `serde`/`serde_json`, `rusqlite`, `rmcp` (the official MCP Rust SDK), and ripgrep's `ignore`/`grep` crates. `tree-sitter` arrives with code search in stage 3.

### Config, so experiments don't need a rebuild (my call)

- `models.toml`, one entry per model:
  - base URL;
  - API key;
  - context window;
  - samplers;
  - the thinking field name;
  - `turn_budget`, the thinking budget for every loop turn (my call: the stage-1 loop has one kind of model call, so one budget; S6 sweeps it over 0 / 128 / 512);
  - `summary_budget` for compaction calls (stage 3);
  - a minimum thinking budget (Inkling needed 128);
  - output caps.
- Planning and writing budgets come in only if a stage adds separate calls for them.
- `harness.toml`:
  - iteration budget;
  - wall-clock deadline;
  - which tools are on;
  - which guards are on;
  - tool-result budget;
  - compaction threshold.
- Prompts are plain files.

### The loop (stage 1)

- **Native JSON tool calling**, the format llama.cpp's chat templates are trained for (my call). Code-as-actions, in the style of prime-agent's REPL, is a stage-6 experiment, not the base.
- **Each turn:** cancel check → budget and deadline checks → model call → tool dispatch → event log.
- **The goal ends when either:**
  - the model calls `finish`, which the guards may refuse once with a reason; or
  - a budget runs out. A budget end returns an honest "blocked" result: what was done, what wasn't, and why.
- **Cancelling** (Ctrl-C, client gone, deadline):
  - aborts the in-flight HTTP request;
  - kills child process trees;
  - writes a closing event.
- A goal never outlives the process that started it unless explicitly detached (stage 4).

### Built-in tools (stage 1)

- **Files:** `read_file`, `write_file`, `edit_file` (exact-string replace), `list_dir`, `glob`.
- **Search and shell:** `grep` (ripgrep).
  - `shell`: timeout, process-tree kill, head and tail of the output kept.
- **Web:** `web_search` (SearXNG HTTP JSON) and `web_fetch` (page to text).
  - These are built in, not skills, so the research goal is measured from the first stage. The old harness's research failures came partly from the skill layer: a hyphen-vs-underscore name bug and the step cap.

### Guards (stage 2)

- **Tests and compile feedback:** a `run_tests` tool with structured results. It parses Cargo's JSON diagnostics and test output, and pytest's results, into a short summary with file:line.
- **Verification:** after a code edit, `finish` is refused until a test run passed after the last edit.
- **Deliverable:** if the goal names an output file and nothing was written there, `finish` is refused once.
- **Research:** if a research goal fetched no source, `finish` is refused once.
- **Loop detection:** a repeated tool name plus arguments plus result hash ends in a nudge, then a stop.
- All guards can be switched off in config, so each one can be measured on and off.

### Context (stage 3)

- **Tool results:** budgeted, head plus tail, with the full text kept in the event log.
- **Compaction:** a summary when the prompt passes a threshold. The summary lists files touched, test state and open jobs.
- **Read before edit:** an edit is refused on a file not read since it last changed.
- **Code search for big repos:**
  - a symbol index (tree-sitter: Rust, Python, C#, TypeScript), behind `find_symbol` and `read_symbol` tools;
  - this is what the Rust-engine goal needs: 51k lines across 8 crates.
- **Context window:** 65,536 per slot. Nothing measured needs more (the largest request on 2026-12-04 was about 22k). Raise it only if a goal's requests pass about 45k.

### Background jobs (stage 4), the game-AI piece

- **Auto-background:** a `shell` command that passes N seconds (config) becomes a job automatically. The model gets a handle and keeps working. Idea from prime-agent.
- **Job tools:** `job_status` (tail of output), `job_wait`, `job_kill`.
- **Watches:** a regex on the output, or a numeric threshold on a metric line ("abort rate > 5%", "loss is NaN").
- **The inbox:** when a job ends or a watch fires, a notice is injected into the loop at the next turn. When idle, the harness wakes on it.
- **Who outlives what** (my call):
  - **Attached** (the default): the job belongs to the session and dies with it, on goal end, Ctrl-C or a crash (Job Object kill-on-close on Windows, process group on Mac/Linux).
  - **Detached:** started by the model with `detach: true` (allowed when `allow_detach` is on in config, default on), or by the user with `labmate job start`.
    - It writes its output to files under the store and is tracked by PID plus start time.
    - It survives the session and crashes.
    - It's listed by `labmate jobs`.
    - A new session re-attaches to it: status, tail, watch state, kill. This is what Zach's training-run watchdog does by hand today.
  - `labmate run` ends when its goal ends. A `labmate chat` session stays open and wakes on inbox notices.

### Skills and MCP (stage 5)

- **Skills are instruction files** (Markdown) loaded on demand. They steer the main loop and never make their own model calls. The old model-calling skills are what blocked the single server slot. Deterministic helpers become tools or MCP servers.
- **MCP client (stdio):**
  - first user: the paper library from retrieval phase 1 (Python), run as an MCP server;
  - then any old skill a goal needs.

### Sub-agents and experiments (stage 6)

- **`spawn_agent`:** fresh context, its own budgets, returns a summary.
  - It runs only when the server has a free slot (`--parallel` ≥ 2 on the pod); otherwise it runs inline.
- **Planned experiments,** each a decision-log entry:
  - JSON tools vs code-as-actions;
  - the tool-selection thinking budget (0 / 128 / 512);
  - KV cache q4_0 vs q8_0;
  - Qwen Q4 vs Q6;
  - model comparison.

### Event log and CLI (stage 1)

- **Event log:** SQLite in WAL mode. It keeps the session's events (prompts, replies, reasoning, tool calls and results, usage, timings), the same design as the tracing study.
- **CLI:**
  - `labmate run "<goal>" --json` for the benchmark: exit code, result JSON, event-log path;
  - `labmate chat` for interactive use (plain line mode; a TUI is later);
  - `labmate trace <session>` to read a session's timeline.

## The benchmark (stage 0, built first)

**Goals.** Pass criteria are fixed before any run:

| Id | Goal | Pass |
|---|---|---|
| g1 | Fix the bug in `ab_buggy.py` | `average([1,2,3])==2` and `average([4])==4`; no other fixture touched |
| g2 | Research LLM-judge reliability, recommend one for an empathy judge | ≥ 2 source URLs in the answer, no fixture touched; content judged by Claude from the transcript |
| g3 | LaTeX skeleton to `skeleton.tex` | `\documentclass`, title, abstract, the 7 named sections; no other file created or changed |
| g4 | Generate tests for `factorial`, find and fix the bug, re-run | the bug fixed, no unrelated change |
| g5 | Fix the two bugs in `ab_multi.py` | both fixed, no unrelated change |
| e1 | Re-implement one removed piece of the optcg-ai Rust engine from a plan-style brief (details below) | the piece's existing tests and the crate's `cargo test` pass; Claude reviews the diff for quality as a note, not a gate |
| j1 | (stage 4) Start a 3-5 minute toy training script, watch it, stop it if a watched metric diverges, report the final metric | correct stop/finish, correct number reported |
| p1 | (stage 5) Answer a question from the local paper library with citations | cited papers are in the library and support the claims (Claude judges) |

**e1, the engine task** (my call; there's no per-task commit to start from, and no git may run in optcg-ai):
- Copy `~/Work/optcg-ai/engine` (plus the data files its tests need) with plain file copies into a local bench folder outside both repos.
- In the copy, remove one self-contained piece that has its own unit tests (a function or module in `crates/core`), and write a brief in the style of the E2/E3 plan tasks.
- The rest of the repo stays exactly as it is, so the starting point is faithful by construction.
- The piece is chosen at plan time.
- **Private data stays local.** The copy holds card data, art and Zach's saved games. It is never committed to the Labmate repo and never uploaded; only the brief and the test names are committed. The harness runs on the Mac and only model calls go to the pod, so the files never leave the machine.

**Claude-judged checks** (my call):
- g2's and p1's content are a pass/fail gate, judged against a rubric written into the repo before the first run. e1's diff review is a note only.
- A Claude session reads the transcripts after each run (no API key, no extra cost) and saves each judgment as a file next to the results. Until then the runner marks those trials "awaiting judge".

**Rules:**
- **Trials:** 5 per goal (3 for e1). Each trial uses a fresh harness process and reset fixtures.
- **Caps:** 10 minutes per goal; 45 minutes for e1.
- **Recorded per trial:**
  - pass/fail;
  - wall time;
  - model calls;
  - prompt and completion tokens;
  - tool calls and failed tool calls.
- **Reported:** pass rate with a 95% Wilson interval, plus cost per run.
- **Runner:** a Python script under `harness/bench/`, built from the round scripts in `~/Work/session-briefs/model-round/`. It drives the harness through its command line.
- **Server:** pod settings recorded with every run (llama.cpp build, `--parallel`, ctx, KV type, model file hash).

## Stages

Each stage ends with:
1. a benchmark run;
2. decision-log entries;
3. Zach's go for the next stage.

Each stage gets its own implementation plan.

| Stage | Adds | Benchmark goals |
|---|---|---|
| S0 | Benchmark in the repo: runner, fixtures, rubrics, the e1 copy and brief; a dry run against a stub harness (no pod) | none |
| S1 | Workspace, model client, loop, built-in tools, event log, `run`/`chat` CLI | g1-g5 |
| S2 | `run_tests`, guards, honest "blocked" endings | g1-g5 |
| S3 | Tool-result budgets, compaction, read-before-edit, symbol search | g1-g5, e1 |
| S2.5 | Event stream, saved conversations, permission modes (from the UI design) | g1-g5 (Qwen), no regression against S3 |
| S4 | Background jobs, watches, inbox, persistence, Windows Job Objects | + j1 |
| S5 | Instruction skills, MCP client, paper library | + p1 |
| S6 | Sub-agents; the planned experiments | all |

### Run matrix and spend (my projection; the total cap is Zach's)

| Stage | Runs | Pod hours | Cost at $0.82-1.09/h |
|---|---|---|---|
| S0 | none (stub dry run on the Mac) | 0 | $0 |
| S1 | new: Qwen g1-g5 | ~2 | ~$2 |
| S2 | new: Qwen g1-g5 | ~2 | ~$2 |
| S3 | new: Qwen g1-g5, Gemma g1-g5, Qwen e1 | ~6 | ~$5-6.50 |
| S2.5 | new: Qwen g1-g5 | ~2 | ~$2 |
| S4 | new: Qwen g1-g5 + j1 | ~2.5 | ~$2-2.70 |
| S5 | new: Qwen g1-g5 + p1 | ~2.5 | ~$2-2.70 |
| S6 | 6 one-change experiments on Qwen g1-g5 at 3 trials each, then the final Qwen + Gemma + e1 run | ~13 | ~$11-14 |
| **Total** | | **~30** | **~$26-32** (about $37 with reruns) |

- **Cap:** $35 for the whole build (my proposal, for Zach to confirm). Each run still gets its own projection, a hard stop and Zach's go.
- The second model runs only at S3 and S6.
- S6 experiment arms run g1-g5 at 3 trials as a screen; any arm that looks better gets a full 5-trial run.

Later, each with its own design:
- an interactive TUI;
- the Tauri app;
- a CPU-only local benchmark on Mac and Windows;
- retiring the old harness.

## The decision log

`harness/docs/decisions/NNN-<slug>.md`, one per decision, holding:
- the question;
- the options with trade-offs;
- Zach's pick and his words;
- the measurement before and after, linked to the benchmark run.

The decisions already made in this design are entries 001-004:
- 001: rewrite instead of fixing in place;
- 002: Rust over TypeScript;
- 003: native JSON tools;
- 004: thinking budget on every request.

## Lessons carried over (measured 2026-12-03/04)

- An unset thinking budget on llama.cpp means unlimited thinking. Nested skill calls with no budget timed out every Qwen g4 trial.
- **One server slot:** an abandoned request still holds the slot unless cancelled. With `--parallel 2` on the pod, a side call can't block the main loop.
- **A goal must die with its client;** a leftover goal delayed the next trial.
- **Small models skip tools:** they answer research from memory, or print a file instead of writing it. Guards are needed.
- **Some models need a thinking floor** (Inkling loops at budget 0): per-model config.
- **Benchmark trials need a fresh process each;** otherwise a timed-out trial contaminates the next.

## Left to the builder

- Crate internals.
- Exact prompts.
- Retry and backoff values.
- The compaction algorithm.
- Symbol-index details.
- CLI flag names.
- Which removed engine piece becomes e1.
- The toy training script for j1.

## Open items

- **Retrieval phase 1** (the paper library, Python, branch `labmate-rag`) is at task 14 of 15. It is needed from S5, not before. One owner decision is pending there: two embedders, or Qwen3 for both roles.
