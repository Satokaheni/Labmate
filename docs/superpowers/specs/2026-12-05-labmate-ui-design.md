# Labmate's desktop app: design

Status: draft, awaiting Zach's approval (2026-12-06).
Branch `labmate-ui`, worktree `.claude/worktrees/labmate-ui`, cut from `labmate-rs` at 9e4afd3.

"(my call)" marks a choice I made that Zach hasn't confirmed. Everything else he decided or said.

This is the GUI that the harness design (`2026-12-04-rust-harness-design.md`) left out: "A Tauri app reusing the React UI is later and gets its own design." It does not reuse the old React UI (see "What exists today").

## Why

Labmate is a hobby and a portfolio piece, where Zach learns how agent harnesses are built and what open models can do. The new Rust harness has only a CLI. Zach wants a desktop app that looks and feels like the DeepSeek Harness (dsh) desktop/web app: "I like how their UI looks."

He wants all of what dsh shows:
- the calm, clean look: white or near-black surfaces, hairline borders, soft shadows, lots of space;
- how a run is shown: reasoning folded into a "Think" row, compact tool rows with status dots, a one-line summary per run;
- the input box: a floating rounded card with pills and a send button that turns into Stop;
- the layout: a collapsible sidebar, a right panel, Chat and Trace tabs.

He will use it for all four of:
- real work in chat, the way he uses Claude desktop;
- watching a run live;
- digging into past runs and benchmark trials;
- showing it off (demos, screenshots, the README).

## What success looks like

- Someone who knows dsh's app sees the same calm and finish, but Labmate's own identity: lab violet, Labmate's mark, none of DeepSeek's brand.
- A run is readable live. Reasoning, tool calls, guard refusals, approvals, blocked endings and token use show as they happen.
- The Trace tab answers Zach's two questions about a past run or trial:
  - why it failed or got stuck;
  - where the time and tokens went.
- It runs well on a Mac (pass criteria under U0 below). CPU-only Windows laptops come in a later step (W).
- Adding the harness pieces the app needs changes no benchmark result. The benchmark run after them meets the harness design's no-regression rule.
- It looks good enough for README screenshots.

## Goals

1. **A desktop chat app in the dsh style,** driving the new Rust harness in-process.
2. **A live run view:** streaming reasoning and answer text; tool, guard and approval rows; a summary line per run.
3. **Saved conversations:** a sidebar of chats grouped by workspace, which can be reopened and continued after a restart.
4. **Permission modes with approvals** (Zach): Read only, Workspace write and Full access. In the app, risky actions stop and ask Reject / Allow once / Always allow.
5. **A Trace tab** for any session, live or past: a step ledger with a waterfall strip pinned above it.
6. **A Runs page** that lists benchmark runs and their trials and opens any trial in the Trace tab.
7. **Mac now; CPU-only Windows 10/11 laptops later.** Zach chose "Mac only for now" (2026-12-06). Windows gets its own step (W) after U3. Until then nothing in the app may be Mac-only without a Windows path, so W is porting and testing, not a redesign (my call).

## Non-goals

- Copying any code or brand asset from `~/Work/deepseek-harness`. Ideas only; the clone is read-only and never run.
- Showing full prompts, or comparing runs or trials, in the UI (Zach: "should be logged but I don't think we need them in the UI"). The event log keeps both possible.
- A Plan pill or plan mode. The harness has none, and the harness design's anti-goals rule out a feature added because another harness has it (my call). It can come back with a stage that measures it.
- Steering a run mid-way (my call). A message typed during a run waits in a queue; mid-run input would be a harness feature to measure first.
- Starting or stopping pods or SSH tunnels from the app (my call). That stays with the bench scripts and their hard stops.
- A browser panel. Labmate has no browser tool (my call).
- Editing `models.toml` or guard settings in the app (my call). The app shows them; the config files stay the source.
- Multi-user use, remote access, or a `labmate serve` HTTP server. The event stream below makes a server easy later; nothing needs one now.
- Changing or retiring the old frontend (`services/frontend`). It stays as it is.
- Code signing, notarisation and auto-update (my call). Unsigned builds are fine for personal use and demos.
- A terminal UI.

## Anti-goals (failure even if it "works")

- **Looking like DeepSeek's product:** their blue, the fish or whale marks, the wordmark, or their copy ("Deep diving"). See `BRAND_GUIDELINES.md` in the clone.
- **The UI spending tokens:** the app never makes model calls of its own. Chat titles come from the first message, not from a model (my call).
- **Claiming what didn't happen:** a run's status comes only from the harness's end event (done / blocked / cancelled / model error), never inferred by the UI.
- **The app and the CLI behaving differently:** both run the same loop with the same config. Only the defaults differ (permission mode, below).
- **The old frontend's failure modes:**
  - a 2,000-line screen file with inline colours;
  - a list order that followed message arrival;
  - mode tabs that did nothing;
  - a session switch that silently showed the wrong chat.
  Every colour comes from one token file, and order comes from stored timestamps.
- **Sluggish on a CPU-only laptop.**

## Constraints

- **Stack (Zach): Tauri 2 with a React + TypeScript view.** Pin the current Tauri 2.x, React 19, Vite and TypeScript at plan time.
- **The harness core runs in the app's process.** The Tauri Rust side links `lm-core`, `lm-model`, `lm-tools` and `lm-store` as path dependencies. No local server, no ports.
- **Rust is the source of the event types.** TypeScript types are generated from them, never hand-written twice (my call).
- **Where the code lives** (my call):
  - a new top-level `app/` folder in the Labmate repo;
  - its own Cargo workspace (`app/src-tauri`);
  - the React project in `app/ui`.
  The harness workspace's `Cargo.toml` and `Cargo.lock` stay untouched, so S3-S6 work never conflicts with app work, and `cargo build` in `harness/` stays CLI-only for the benchmark.
- **Platforms:**
  - macOS (Apple Silicon first): WKWebView. Built and checked on Zach's Mac.
  - Windows 10/11 x64, at step W: WebView2, with the installer's bootstrapper if it's missing. Must work without a discrete GPU. Tauri can't reliably build Windows apps from a Mac, and commits are never pushed, so W builds on a Windows machine.
- **Fonts are bundled.** Nothing is loaded from the network at runtime.
- **The CLI stays the single `labmate` binary** the harness design promises. The app is a second, separate build.

## Approaches considered

The look is HTML and CSS, so any webview stack can reach it. The options differ in how much of the hard part comes ready-made: streaming markdown with code and maths, and a long trace list that stays smooth.

| | What | Trade-off | Picked |
|---|---|---|---|
| A | **Tauri 2 + React/TypeScript.** Rust shell with the harness in-process; events streamed to the view over a Tauri channel. | The same kind of stack dsh uses for this look (React 19, Shiki, KaTeX, a virtualised list). Mature libraries for every hard part, and the coding model is most fluent here. Costs some TypeScript in the repo. | **Yes (Zach)** |
| B | **Dioxus 0.7 desktop, all Rust.** Rust app logic draws HTML/CSS into the same system webview. | One language and a rarer resume line. But 0.8 is in progress with breaking changes on main, there is no mature virtualised list, maths still needs KaTeX's JavaScript, and expect more fix-up rounds from API churn. | No (runner-up) |
| C | **Native Rust GUI** (egui, iced, Slint, GPUI) | Can't reach the look; weak rich text and markdown. GPUI is unstable outside Zed, and GPU-first renderers are the shakiest on low-end Windows. | No |

- Leptos in Tauri (Rust compiled to WebAssembly) was dropped. It pays the costs of both A and B.
- **Why A:**
  - Zach's bar is Claude desktop with dsh's polish.
  - The pieces that make a chat app feel finished are mature in React.
  - The engineering worth learning stays in Rust: the event stream, permissions, the store and the app shell.
- **An independent reviewer on another model,** which never saw my pick, also chose A with B as runner-up. We both put the main risk in the same place: streaming render speed in long sessions on a CPU-only Windows laptop. U0 below measures it on the Mac now; step W measures it on Windows later.

## What exists today

- **The harness** (`harness/`, branch `labmate-rs`):
  - `lm-model` streams `Delta::Text`, `Delta::Reasoning` and `Delta::ToolCallStart` through a callback.
  - The agent loop passes that callback a no-op (`lm-core/src/agent.rs`, `let mut on_delta = |_| {};`). Nothing live leaves the loop today.
  - Each step is written to SQLite after it completes (`lm-store`: tables `sessions` and `events`). The event kinds are goal, model_request, model_response, tool_call, tool_result, budget, cancel, guard and end.
  - Timings already exist: `model_response.elapsed_ms` and `tool_result.duration_ms`.
- **There's no conversation in the store.** `labmate chat` keeps the message history in memory (`lm-cli/src/chat.rs`), and each message becomes its own session.
- **The harness never asks permission.** Every tool runs. The file tools (read, write, edit, list, glob, grep) are already confined to the workspace by `resolve_in_workspace` (`lm-tools/src/paths.rs`), for reads and writes alike. `shell` and `run_tests` run in the workspace but can touch anything.
- **The harness has not run on Windows.** Process-tree kill exists only for Unix (`lm-tools/src/process.rs`); the harness design puts Windows Job Objects at S4.
- **Tool output is capped before the model sees it and before it is stored** (`tool_result_chars`, 16,000). Keeping full text in the log is harness stage S3.
- **Benchmark trials** each have their own store: `bench/runs/<run>/<trial>/events.db`. A run's rows live in `bench/runs/<run>/results.jsonl`, plus `meta.json`.
- **The old frontend** (`services/frontend`; Electron, React 18, Tailwind 3) is only a source of ideas. Its chat screen is one 2,087-line file with inline styles and a hand-rolled markdown renderer, written against the old Python WebSocket protocol. Patterns worth keeping:
  - one reducer over a typed event stream;
  - sticky-bottom auto-scroll;
  - order by stored timestamps;
  - a welcome screen with starter chips;
  - the orbit mark (`LabmateMark.tsx`) as the basis for Labmate's icon.
- **Mockups from the brainstorm** are in `2026-12-05-labmate-ui-mockups/`, next to this file: the chat screen in lab violet, and the trace layouts.

## The design

### Harness changes first: step S2.5 (Zach: "seams after S2, app alongside S3+")

This step comes right after S2 lands, in the harness's own branch sequence. It gets its own plan, a benchmark run (Qwen g1-g5) and a decision-log entry. All three changes must leave `labmate run` and the benchmark unchanged.

**1. A live event stream from the loop.**
- The loop sends typed events to any number of subscribers. The app subscribes; the store writer can become one too.
- The stream carries everything the store logs, plus the live deltas:
  - run started (goal, workspace, model, limits);
  - reasoning text and answer text as it arrives;
  - a tool call starting (name, from `ToolCallStart`), then its arguments;
  - each tool result (ok or error, meta, `duration_ms`, and the same output text the store keeps);
  - model-call usage and `elapsed_ms`;
  - guard actions (nudge / refuse / stop, with the message);
  - approval requested and approval answered;
  - cancel;
  - run ended (status, answer, stats).
- What gets stored (my call):
  - Text and reasoning deltas are not stored; the store keeps each finished reply, as now.
  - Approval requests and answers are stored as a new event kind, so a reopened chat or trace shows the waits, and "Always allow" survives a restart.
  - Everything else is stored exactly as today. The screen never shows a stored event differently from the log.
- `lm-store` and `labmate trace` learn to skip event kinds they don't know, with a one-line note, so later stages can add kinds without breaking older readers (my call).
- The mechanism, the names and how a slow subscriber is handled are left to the builder. A slow app must never stall the loop.

**2. Saved conversations.**
- **The store gains conversations:** id, title, workspace, created_at, updated_at, model. Each session records its conversation and its turn number.
- **Reopening a chat continues with exactly the message history the model would have had** if the app had stayed open. How the history is stored or rebuilt is the builder's call.
- **The store gets a schema version** (SQLite `user_version`) and a migration from today's schema. Old sessions show up as one-turn conversations (my call).
- **Titles:** the first goal, shortened; renaming and deleting are supported. No model call.
- **`labmate chat` gains `--resume <conversation>`,** so the CLI and the app share the feature (my call).

**3. Permission modes and approvals (Zach).**
- **Three modes,** set by `permission_mode` in `harness.toml`, by `--permission` on the CLI, or by the pill in the app:

| Mode | Reads, search, web | `write_file`, `edit_file` | `shell`, `run_tests` |
|---|---|---|---|
| Read only | allowed | refused | refused |
| Workspace write | allowed | allowed | ask |
| Full access | allowed | allowed | allowed |

- **File tools stay confined to the workspace in every mode,** as they are today (my call). So Full access is exactly today's behaviour, and S2.5 doesn't change `lm-tools`' path checks. The real risk outside the workspace is `shell` and `run_tests`, and those are what ask.
- **Asking:**
  - The loop sends an approval request and waits for one of: Reject (the tool result tells the model the user refused), Allow once, or Always allow.
  - The approval card shows the tool, the exact command and the folder it runs in.
  - "Always allow" lasts for the conversation and covers that tool; for `shell` it covers the command's first word, e.g. `cargo` (my call).
  - The wall-clock deadline pauses while waiting, so a run isn't killed while you read the prompt (my call). The trace's "where the time went" bar names that wait.
- **Where it asks:**
  - The app shows an approval card in place of the input box.
  - `labmate chat` asks y / n / a on the terminal.
  - Anywhere nothing can answer, an ask becomes a refusal with a clear message: `labmate run`, `--json`, no TTY.
- **Defaults** (my call): `labmate run` and the benchmark use Full access, so stage numbers don't move. `labmate chat` and the app use Workspace write.

### The app's shape

- One window. The Rust side owns a tokio runtime, the `Store`, and one `Agent` per active run. The view talks to it through:
  - Tauri commands for requests (send a message, stop, answer an approval, list and rename conversations, open a trace, list bench runs);
  - one Tauri channel per run for its events.
- The view keeps its state in one reducer over the event stream, keyed by conversation and session. That's the old frontend's best pattern, minus its session-id bugs.
- Several conversations can run at once (my call). A finished run in a background chat leaves an unread dot in the sidebar.
- **Stop** cancels the run's token, which aborts the model request, kills child process trees and writes the cancel event. This is the existing Ctrl-C path.
- **A model that can't be reached** shows as a banner with Retry, not a crash. A run that ends in a model error shows a red end row with the server's message.

### Layout

The window has three columns: sidebar, centre and right panel, each resizable (proportions follow dsh; the builder tunes the pixels).

- **Sidebar** (about 264-420 px; collapses to an icon rail, then to a drawer on narrow windows):
  - Labmate's mark and name;
  - New chat (⌘N / Ctrl+N);
  - Search, which filters chats by title (my call);
  - Runs;
  - the chats, grouped by workspace folder: 5 per group plus "Show more", newest first by `updated_at`, with an unread dot;
  - Settings, pinned at the bottom.
  - On macOS, a translucent sidebar with an inset title bar; on Windows, a plain sidebar with the standard title-bar controls (my call).
- **Header:** a breadcrumb (workspace / chat title), the Chat | Trace tabs, and a menu with rename, delete, and "show workspace in Finder/Explorer".
- **Centre column:** the chat, clamped to about 680-880 px wide.
- **Right panel** (closed by default; opens from a tool row or the header):
  - **Files:** the workspace tree, a file preview with highlighting, and the diffs this run made, built from the `edit_file` / `write_file` events in the log, not from git (my call).
  - **Output:** the selected tool call's output as the log keeps it (shell, run_tests, web_fetch). Until harness S3 keeps full text, that's the same capped text the model saw; the panel says so when it's cut (my call).
  - **Jobs:** comes with harness S4 (live job logs, watches, kill).

### Chat tab

- **User message:** a right-aligned bubble in the soft accent colour.
- **Answer:** plain full-width markdown: GitHub-flavoured markdown, highlighted code blocks with a language label and Copy, and LaTeX maths.
- **The run, in order, as it happens:**
  - **Think row:** collapsed to one line, showing a live one-line excerpt of the reasoning with a shimmer while it streams, and how long it took. Click to unfold the full reasoning in secondary colour.
  - **Tool rows:** a status dot (spinner while running, green ok, red error) and plain words. Examples: "Read `ab_buggy.py`", "Edited `ab_buggy.py` +1 −1", "Ran tests `pytest` · 4 passed", "Searched the web: …". Click to unfold the arguments and a short result; "Open output" shows the whole thing in the right panel.
  - **Guard rows:** an amber dot with the guard's action, and its message as an amber note underneath. Example: "Not yet: code changed since the last passing test run."
  - **Approval card:** replaces the input box until answered. It shows what will run and where, with Reject / Allow once / Always allow.
  - **Running line:** a shimmering status with elapsed time, while the loop works.
  - **End line:**
    - "Done in 41s · 5 tool calls · 1 guard refusal · 18.2k tokens";
    - or "Blocked: deadline", with the harness's own done / not done / why;
    - or "Stopped";
    - or "Model error".
- **Input box:**
  - **The card:** a floating rounded card that grows to about 14 lines.
  - **Bottom row, left:**
    - **+** opens "Mention a file" (inserts an `@path` into the message, with a fuzzy search over the workspace) and "Choose workspace" (my call: Labmate has no attachments);
    - the permission pill.
  - **Bottom row, right:**
    - **The model pill** lists `models.toml` entries, with a dot for "endpoint answers", and an effort choice that sets the thinking budget (0 / 128 / 512 / the model's default) (my call).
    - **Send** (an up arrow in the accent colour), which becomes **Stop** during a run.
  - **Keys:** Enter sends, Shift+Enter adds a line, Esc twice stops, ↑ recalls the last message.
  - **A message sent during a run is queued** and goes once the run ends.
  - **Under the card:** tokens per second for the last model call, and context fill (the last call's prompt tokens out of the model's context window).
- **Empty state:** Labmate's mark, one short line, a workspace chip, the input box centred, and starter chips for Labmate's jobs: fix a bug, find papers, LaTeX skeleton, and (after S4) watch a job.

### Trace tab (Zach: ledger with a waterfall strip)

The Trace tab works on the open chat's sessions, live or finished, and on any benchmark trial opened from Runs. It reads the stored events; for a live run it also follows the stream.

- **Summary chips:** status and reason, wall time, model calls, tool calls and failures, guard refusals, and tokens (prompt / completion / reasoning).
- **"Where the time went" bar:** model time, tool time (naming the biggest tool, e.g. "cargo test 11m"), time waiting for your approval, and the rest. It's computed from `elapsed_ms`, `duration_ms`, approval events and event timestamps.
- **Waterfall strip,** pinned above the ledger:
  - lanes for model calls, tool calls (failed ones in red) and guard actions;
  - token use per model call;
  - a time axis.
  - Clicking a bar scrolls the ledger to that step and selects it.
- **Step ledger:**
  - one row per step: time offset, status dot, a plain-words label, a duration bar and tokens;
  - failures and guard rows stand out in colour;
  - clicking a row unfolds it to the error text (failing tests with file:line, the tool's error), the guard's message, and the start of the model's next reasoning.
  - It is virtualised, so a 5,000-event trial scrolls smoothly.
- A chat with several turns shows one trace per turn, with a turn picker at the top (my call).

### Runs page

- **Root folder:** the root defaults to `harness/bench/runs` in the configured Labmate checkout and can be changed in Settings.
- **Runs:** each is listed by name and date, with model, goals and trial count from `meta.json`.
- **Trials:** opening a run lists its trials from `results.jsonl`: goal, trial, pass / fail / awaiting judge, status, time, tokens.
- **Opening a trial:** it opens in the Trace tab, reading its `events.db` read-only.
- No comparison view (Zach).

### Settings

A modal with:
- theme (system / light / dark);
- text size;
- default workspace;
- default permission mode;
- the config folder and bench-runs folder;
- a read-only view of the models and of which guards are on.

### Look

These values come from the mockups. Every colour lives as a CSS variable in one token file; no hex values appear anywhere else.

| Token | Light | Dark |
|---|---|---|
| Background | `#FFFFFF` | `#141517` |
| Sidebar | `#F8F9FA` | `#1A1B1D` |
| Surface (cards, input box) | `#FFFFFF` | `#232426` |
| Code block | `#F6F7F8` | `#1C1D1F` |
| Text | `#101215` | `#F4F5F6` |
| Secondary text | `#5F646B` | `#C9CCD1` |
| Tertiary text | `#868A91` | `#9A9FA6` |
| Borders | `rgba(0,0,0,.09)` / `.14` | `rgba(255,255,255,.08)` / `.14` |
| Hover | `rgba(30,40,60,.06)` | `rgba(255,255,255,.07)` |
| **Accent: lab violet (Zach)** | `#6D5DF5` | `#9D90FF` |
| Soft accent (user bubble, selection) | `#EFEDFE` | `#2A2B2E` |
| OK / warning / error | `#22A55A` / `#D98A06` / `#D93636` | `#3CC474` / `#F0A73A` / `#F06060` |

- **Type:**
  - the system UI font stack;
  - monospace: SF Mono, JetBrains Mono (bundled), Consolas;
  - sizes: body 14/22; rows 13; meta 12; code 12/19; code-block header 11.
  - Text size is adjustable in Settings.
- **Shapes:**
  - hairline borders (0.5 px where the screen supports it);
  - very soft shadows;
  - radii: rows 8, buttons 12, code blocks and panels 14-16, the bubble 18, the input box 24.
- **Motion:** 100-300 ms ease-out, and a 1.8 s shimmer on live text only. Everything respects the OS's reduced-motion setting.
- **Mark:** Labmate's own orbit glyph, with the accent dot.

### Build order

Each step gets its own implementation plan and ends with Zach's go.

| Step | What | Done when |
|---|---|---|
| U0 | **Render spike, throwaway, outside the repo.** Tauri + React fed a canned event stream: 3k reasoning tokens, 2k answer tokens with code and maths, and 5 tool rows at about 100 tokens/s. Plus a trace of 5,000 events. | Measured on the Mac: frame time and CPU recorded, and Zach sees no stutter while streaming or scrolling. If it fails, batch deltas per frame and memoise finished markdown blocks, then re-measure. If it still fails, this design comes back to Zach. |
| S2.5 | Harness changes: event stream, conversations, permissions (above) | Its plan's tests pass, existing CLI tests pass, and the Qwen g1-g5 run shows no regression against S2 |
| U1 | `app/` scaffold; chat tab with the live run view; conversations; input box; approvals; themes; tokens | On the Mac, a real goal runs from the app against the pod model, and can be stopped, approved and reopened after a restart |
| U2 | Trace tab and Runs page | A real S1/S2 benchmark trial opens and shows why it failed and where the time went |
| U3 | Right panel (Files, Output); Settings; empty state; macOS packaging (`.dmg`, unsigned) | Installs and runs from the `.dmg`; screenshots for the README |
| W | **Windows,** its own design check and plan when Zach wants it. Covers: a Windows build machine; the harness on Windows (shell via the Windows shell, process-tree kill with Job Objects, which the harness design puts at S4); the U0 speed check on a CPU-only laptop; and the Windows installer. | The U1-U3 checks pass on a CPU-only Windows laptop |
| Later | Jobs panel (with harness S4); skill and MCP rows (S5); sub-agent rows (S6) | With each stage |

**Known risk:** streaming speed on a CPU-only Windows laptop was the main risk both reviews named. With Windows at W, it stays unmeasured until then. U0's Mac numbers give the baseline to compare against.

### Testing (my call)

- **Rust:**
  - unit tests for the event stream (order; every stored event also streamed);
  - permission decisions per mode and tool;
  - resume reproducing the same history;
  - the store migration.
  - The existing harness tests keep passing.
- **UI:**
  - Vitest tests for the reducer, fed recorded event streams from real `events.db` files;
  - component tests for each row kind.
- **Replay mode:** the view can run in a plain browser on a recorded stream, without Tauri. That gives fast visual checks and repeatable screenshots.
- **Zach looks at it on the Mac** at the end of U0, U1, U2 and U3.

## Left to the builder

- The event-stream mechanism, event names and payloads, and the slow-subscriber policy.
- How conversation history is stored or rebuilt.
- The TypeScript type generator (for example ts-rs or tauri-specta).
- The CSS approach (CSS Modules or Tailwind 4) over the token file.
- The libraries for markdown, highlighting, maths, virtualised lists and icons, as long as they are maintained and permissively licensed. Headless UI primitives are allowed.
- Exact pixel sizes, keyboard shortcuts beyond those named, and window sizes.
- The canned stream and the measurement method for U0.

## Open items

- **Branches:** S2.5 lands on `labmate-rs`; app work branches from a `labmate-rs` that has S2.5. Settled at plan time.
- **Windows (W):** which machine builds it, and whether Claude reaches it over SSH. Decided when W starts.
