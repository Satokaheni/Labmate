# Labmate UI U0 render spike: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A throwaway Tauri 2 + React app that streams a canned agent run and scrolls a 5,000-event trace in the dsh style, so we can measure on Zach's Mac whether the chosen stack renders smoothly before anything real is built.

**Architecture:**
- The Rust side plays a scripted run (think-row filler text, tool rows, a guard refusal, a markdown answer with code and maths) through a Tauri `Channel` at a set token rate. It also generates a synthetic trace.
- The React side folds the events into view state with one pure reducer. It renders the chat in two modes: `naive` (one update per event, whole answer re-parsed) and `batched` (updates coalesced per animation frame, finished markdown blocks memoised).
- An in-page frame meter and a CPU sampler record the numbers. A summary script turns them into a table.

**Tech stack:**
- Tauri 2.13 (`tauri` 2.13.0, `tauri-build` 2.8.0, `@tauri-apps/cli` and `@tauri-apps/api` 2.13.0);
- React 19.3.1, Vite 8.4.1, `@vitejs/plugin-react` 6.3.1, TypeScript 7.0.2;
- react-markdown 10.1.0, remark-gfm 4.0.1, remark-math 6.0.0, rehype-katex 7.0.1, katex 0.19.1, shiki 4.6.0;
- @tanstack/react-virtual 3.14.32;
- Vitest 5.1.2, jsdom 31.0.1, @testing-library/react 16.3.3;
- Python 3 with pytest 9 for the summary script.

**Spec:** `docs/superpowers/specs/2026-12-05-labmate-ui-design.md` (approved 2026-12-06), step U0 under "Build order". Mockups: `docs/superpowers/specs/2026-12-05-labmate-ui-mockups/`.

## Global constraints

- **Throwaway, outside the repo.** All spike code lives in `~/Work/labmate-ui-spike/`, its own local git repo, never pushed. The Labmate repo gets only this plan and the results note (Task 7). Keeping any spike code later is a new request that goes back through design.
- **Nothing from `~/Work/deepseek-harness`.** Don't copy its code or assets, and never run anything from it. Use none of DeepSeek's brand: no blue `#4176E6`, no fish or whale marks, no "Deep diving" copy.
- **Pinned versions:** the list in Tech stack. If a pinned version fails to install or build, use the newest version that does, and note it in the Task 7 results.
- **Package manager:** npm (pnpm isn't installed). The Tauri CLI is the npm devDependency `@tauri-apps/cli`, run as `npx tauri …` (`cargo tauri` isn't installed).
- **Toolchain on this Mac:** Apple M3, 60 Hz Retina display (frame budget 16.7 ms), macOS 26.6, Node 26.3, rustc 1.99.1.
- **Commits:** in the spike repo, `git -c user.email=7896387+Satokaheni@users.noreply.github.com commit`, staged by exact path. In the Labmate repo, the same email, exact paths, branch `labmate-ui`, never pushed. No `git stash`.
- **Colours** come only from `src/styles/tokens.css`, with the design's values verbatim:

| Token | Light | Dark |
|---|---|---|
| `--bg` | `#FFFFFF` | `#141517` |
| `--sidebar` | `#F8F9FA` | `#1A1B1D` |
| `--surface` | `#FFFFFF` | `#232426` |
| `--code` | `#F6F7F8` | `#1C1D1F` |
| `--text` | `#101215` | `#F4F5F6` |
| `--text-2` | `#5F646B` | `#C9CCD1` |
| `--text-3` | `#868A91` | `#9A9FA6` |
| `--border` / `--border-strong` | `rgba(0,0,0,.09)` / `rgba(0,0,0,.14)` | `rgba(255,255,255,.08)` / `rgba(255,255,255,.14)` |
| `--hover` | `rgba(30,40,60,.06)` | `rgba(255,255,255,.07)` |
| `--accent` | `#6D5DF5` | `#9D90FF` |
| `--accent-soft` | `#EFEDFE` | `#2A2B2E` |
| `--ok` / `--warn` / `--err` | `#22A55A` / `#D98A06` / `#D93636` | `#3CC474` / `#F0A73A` / `#F06060` |

- **Dark mode** follows `prefers-color-scheme`.
- **No network at runtime:** system fonts; KaTeX fonts come bundled from the npm package.
- **Pass criteria (from the design; the numbers are my call, since the design leaves the measurement method to the builder):**
  - **Applies to:** the `batched` mode at 100 tokens/s with 30 finished runs above the live one, and the trace scroll.
  - **Per release-build run:** p95 frame ≤ 20 ms, no frame over 100 ms, at most 3 frames over 50 ms, and the final answer text equals the fixture exactly.
  - **Zach's look:** he watches it and sees no stutter.
  - **Recorded only:** the other scenarios.

## Review focus

1. **Half-finished markdown while streaming:** an unclosed code fence or `$$` block, or partial maths, sits in the tail. Expected: it shows as plain text, never throws, and never blanks the answer. Tested in Task 4.
2. **Scrolled up during a run:** reading earlier output while a run streams. Expected: the view doesn't yank the reader back to the bottom; it only follows when already at the bottom. Tested in Task 4.
3. **Fast streams:** at 300 tokens/s the view lags behind. Expected: no event is dropped or reordered, and the final answer equals the fixture. Tested in Task 3 (fold equality) and checked per scenario in Task 6.
4. **Retina and resizing:** the waterfall strip on a 2× display after a window resize. Expected: crisp bars, and a click lands on the bar under the pointer. Tested in Task 5.
5. **Dark mode:** every surface, code block and maths block follows the system theme with no hard-coded light colours. Checked by screenshot in Task 4.

---

### Task 1: Scaffold the spike app and the shell

**Files:**
- Create: `~/Work/labmate-ui-spike/` from `create-tauri-app`, then:
  - `src/styles/tokens.css`, `src/styles/app.css`;
  - `src/App.tsx`, `src/main.tsx`;
  - `src-tauri/tauri.conf.json` (window title "Labmate UI spike", 1280×820, identifier `dev.labmate.uispike`).

**Interfaces:**
- Produces:
  - `App` renders a 3-column grid: a sidebar of 264 px with static chat names; the centre with a header holding "Chat | Trace" tabs (state `tab: 'chat' | 'trace'`) and an empty body; no right panel.
  - A Start button and the query params `mode`, `rate`, `history` come in Task 4.

- [ ] **Step 1:** Run `npm create tauri-app@4.7.5 labmate-ui-spike -- --template react-ts --manager npm` in `~/Work`, answering identifier `dev.labmate.uispike`. Then pin every version in Tech stack in `package.json` and `src-tauri/Cargo.toml`, and run `npm install`. Run `git init` and `git -c user.email=… commit` of the untouched scaffold.
- [ ] **Step 2:** Write `tokens.css` with the Global constraints table as `:root` variables, plus a `@media (prefers-color-scheme: dark)` block. Write `app.css` for:
  - the grid;
  - hairline borders (`0.5px solid var(--border)`);
  - the tabs as a segmented control.
- [ ] **Step 3:** Run `npm run build`. Expected: exit 0.
- [ ] **Step 4:** Run `npx tauri dev`. Expected: a window titled "Labmate UI spike" shows the sidebar, the header and the tabs; clicking a tab switches it. Then close the window.
- [ ] **Step 5:** Commit: `spike: scaffold, tokens, shell`.

### Task 2: The canned run on the Rust side

**Files:**
- Create:
  - `src-tauri/src/stream.rs`;
  - `src-tauri/fixtures/answer.md`.
- Modify: `src-tauri/src/lib.rs` (module and command registration).
- Test: `src-tauri/src/stream.rs` (`#[cfg(test)] mod tests`).

**Interfaces:**
- Produces, in `stream.rs`:

```rust
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpikeEvent {
    RunStarted { goal: String },
    Think { text: String },
    Text { text: String },
    ToolStart { id: u32, name: String },
    ToolResult { id: u32, ok: bool, label: String, summary: String, duration_ms: u64 },
    Guard { action: String, message: String },
    End { status: String, elapsed_ms: u64, tool_calls: u32, guard_refusals: u32, tokens: u32 },
}
pub struct ScriptItem { pub event: SpikeEvent, pub paced: bool }
pub fn chunk(text: &str) -> Vec<String>
pub fn filler(n_tokens: usize, seed: u64) -> String   // plain filler text for the Think row
pub fn script() -> Vec<ScriptItem>
pub async fn run_script(items: &[ScriptItem], rate_tps: u32, sink: impl FnMut(SpikeEvent))
#[tauri::command] pub async fn start_run(rate_tps: u32, on_event: tauri::ipc::Channel<SpikeEvent>) -> Result<(), String>
#[tauri::command] pub fn script_events() -> Vec<SpikeEvent>   // the whole script, unpaced, for history prefill
```

- **`chunk`:** splits into pieces of at most 4 `char`s, so concatenating them returns the input. One chunk counts as one token.
- **`script`:**
  - The order is: RunStarted; about 1,000 tokens of filler; tool 1 (`read_file`, ok); about 1,000 tokens of filler; tool 2 (`edit_file`, ok); tool 3 (`run_tests`, **failed**, summary "2 failed"); Guard (`refuse`, "Not yet: code changed since the last passing test run."); about 1,000 tokens of filler; tool 4 (`edit_file`, ok); tool 5 (`run_tests`, ok, "4 passed"); the answer; End (`done`).
  - Think and Text items are one chunk each and `paced: true`. Every other item is `paced: false`.
- **`run_script`:**
  - It emits a paced item every `1/rate_tps` seconds, using a `tokio::time::interval` with `MissedTickBehavior::Burst` so the average rate holds.
  - Before each unpaced item it pauses 200 ms, which stands in for tool time.
- **Fixtures:** my own text, plausible debugging and research content.
  - **No think-row fixture.** The Think row's text is `filler(1000, k)` for k = 1, 2, 3: deterministic sentences of 8-14 words, each ending in a full stop, drawn with a fixed-seed generator from a built-in list of about 50 ordinary English words (no rand crate). The renderer only needs text of the right size; its content doesn't matter (ruling R10).
  - **`answer.md`:** about 8,000 characters. It holds a heading, a list, a GFM table, three fenced blocks (`python`, `rust`, `bash`), inline maths (`$...$`) and two `$$` display blocks.

- [ ] **Step 1: Write the failing tests** in `stream.rs`:
  - `chunk_round_trips`: `chunk(s).concat() == s` for an ASCII string, and for a string with `é` and an emoji.
  - `chunks_are_at_most_four_chars`: every chunk has `chars().count()` ≤ 4.
  - `filler_is_deterministic_and_sized`: `filler(1000, 1) == filler(1000, 1)`; `chunk(&filler(1000, 1)).len()` is between 950 and 1,050; `filler(1000, 2)` differs from seed 1.
  - `script_token_counts`: across Think items, 2,850 ≤ total ≤ 3,150; across Text items, 1,900 ≤ total ≤ 2,100.
  - `script_has_five_tools_and_one_guard`:
    - 5 `ToolStart`, each matched by a `ToolResult` with the same `id`;
    - exactly one `ToolResult` with `ok == false`;
    - one `Guard`;
    - the first event is `RunStarted`, and the last is `End` with `tool_calls == 5` and `guard_refusals == 1`.
  - `answer_fixture_has_the_hard_parts`: `answer.md` has ≥ 3 lines starting with ```` ``` ```` + language, ≥ 2 `$$` blocks, and a line matching `^\|.*\|$`.
  - `run_script_holds_the_rate` (`#[tokio::test(start_paused = true)]`): 200 paced items at 100 tps take between 2.0 s and 2.2 s of virtual time, and the sink receives them in order.
- [ ] **Step 2:** Run `cd src-tauri && cargo test`. Expected: FAIL (missing items).
- [ ] **Step 3:** Implement the items above. `include_str!` loads `answer.md`. Register `start_run` and `script_events` in `lib.rs`.
- [ ] **Step 4:** Run `cargo test`. Expected: all 7 pass.
- [ ] **Step 5:** Commit: `spike: canned run stream`.

### Task 3: Event types, reducer and frame batcher (TypeScript)

**Files:**
- Create:
  - `src/run/events.ts` (a TS mirror of `SpikeEvent` exactly as serde emits it: the `type` tag and snake_case fields such as `duration_ms` and `tool_calls`; the real app generates these, but the spike hand-writes them);
  - `src/run/reducer.ts`, `src/run/transport.ts`.
- Test: `src/run/reducer.test.ts`, `src/run/transport.test.ts`, and `vitest.config.ts` (environment `node`).

**Interfaces:**
- Consumes: `start_run`, `script_events` (Task 2).
- Produces:

```ts
export type Item =
  | { kind: 'think'; text: string; done: boolean }
  | { kind: 'tool'; id: number; name: string; status: 'running' | 'ok' | 'error'; label?: string; summary?: string; durationMs?: number }
  | { kind: 'guard'; action: string; message: string };
export interface RunView { goal: string; items: Item[]; answer: string; end?: { status: string; elapsedMs: number; toolCalls: number; guardRefusals: number; tokens: number } }
export const emptyRun: RunView;
export function applyEvents(run: RunView, events: SpikeEvent[]): RunView;            // pure
export function createFrameBatcher(flush: (es: SpikeEvent[]) => void, schedule?: (cb: () => void) => void): { push(e: SpikeEvent): void };
export function startRun(rateTps: number, mode: 'naive' | 'batched', onEvents: (es: SpikeEvent[]) => void): Promise<void>;
```

- **`applyEvents` rules:**
  - Think appends to the last `think` item if it isn't `done`; otherwise it opens a new one.
  - ToolStart and Guard mark an open `think` item `done`.
  - ToolStart adds a `running` tool.
  - ToolResult sets that tool's status, label, summary and duration.
  - Text appends to `answer`.
  - End sets `end` and marks any open `think` item `done`.
- **`startRun`:** `naive` calls `onEvents([e])` per channel message; `batched` goes through `createFrameBatcher` with `requestAnimationFrame`.

- [ ] **Step 1: Write the failing tests:**
  - `think_appends_then_tool_closes_it`: think text equals the two deltas joined; after ToolStart, the think item is `done` and a `running` tool follows.
  - `tool_result_sets_status`: an error result gives `status: 'error'` and its summary.
  - `text_appends_to_answer` and `end_closes_open_think`.
  - `batch_equals_one_by_one`: for a sample built from 40 events (think, tools, guard, text, end), `applyEvents(empty, all)` deep-equals folding them one at a time.
  - `batcher_flushes_once_per_frame`: with a fake `schedule` that stores the callback, 3 pushes then running the callback give exactly one `flush` with 3 events in order; a 4th push schedules a new frame.
- [ ] **Step 2:** Run `npx vitest run src/run`. Expected: FAIL.
- [ ] **Step 3:** Implement `events.ts`, `reducer.ts` and `transport.ts` to the signatures above. `startRun` uses `invoke('start_run', { rateTps, onEvent: channel })` with a `Channel` from `@tauri-apps/api/core`.
- [ ] **Step 4:** Run `npx vitest run src/run`. Expected: 6 pass.
- [ ] **Step 5:** Commit: `spike: reducer and frame batcher`.

### Task 4: Chat view, markdown, the two render modes and history

**Files:**
- Create:
  - `src/chat/ChatView.tsx`, `ThinkRow.tsx`, `ToolRow.tsx`, `GuardNote.tsx`, `EndLine.tsx`, `UserBubble.tsx`;
  - `src/chat/Markdown.tsx`, `src/chat/blocks.ts`, `src/chat/highlight.ts`, `src/chat/scroll.ts`.
- Modify: `src/App.tsx`, which reads `?mode=naive|batched` (default `batched`), `?rate=` (default 100) and `?history=` (default 0) and `?theme=light|dark` (which calls `getCurrentWindow().setTheme(...)`, so no system setting changes), and adds a Start button.
- Test: `src/chat/blocks.test.ts`, `src/chat/scroll.test.ts`, `src/chat/ChatView.test.tsx` (jsdom).

**Interfaces:**
- Consumes: `RunView`, `applyEvents`, `startRun`, `emptyRun` (Task 3); `script_events` (Task 2).
- Produces:

```ts
export function splitBlocks(md: string): { done: string[]; tail: string };   // done.join('') + tail === md
export function shouldStick(scrollTop: number, clientHeight: number, scrollHeight: number): boolean; // within 40 px of bottom
export function ChatView(props: { runs: RunView[]; mode: 'naive' | 'batched' }): JSX.Element;
```

- **`splitBlocks`:** cuts at a blank line only outside a fenced code block (```` ``` ````) and outside a `$$` block. Each block keeps its trailing blank lines. Whatever follows the last cut, including an unclosed fence or `$$`, is the `tail`.
- **`Markdown`:**
  - It uses react-markdown with remark-gfm, remark-math and rehype-katex (`{ throwOnError: false }`), and imports `katex/dist/katex.min.css`.
  - Fenced code goes through `highlight.ts`: one Shiki highlighter, created once, with the themes `github-light` and `github-dark` and the languages python, rust and bash, and an `(lang, code)` cache. Until a block's highlight is ready it shows plain `<pre>`.
- **Modes:**
  - `naive` renders the whole answer as one `Markdown`.
  - `batched` renders each `done` block as a memoised `Markdown` keyed by index, and the `tail` as plain text in the same font.
- **Rows** follow the mockup `2026-12-05-labmate-ui-mockups/chat-screen.html`:
  - **Think row:** "Think" plus a one-line, ellipsised excerpt of the last 80 characters, with a shimmer while not `done`. It unfolds to the full text (`white-space: pre-wrap`).
  - **Tool rows:** a 7 px status dot (spinner while running) with the label and summary.
  - **Guard:** an amber note.
  - **End line:** "Done in {s}s · {n} tool calls · {g} guard refusal(s) · {k}k tokens".
  - **Other:** the user bubble uses `--accent-soft`, and the answer column is clamped to 680-880 px.
- **History:** `?history=N` puts N finished runs above the live one, each built by `applyEvents(emptyRun, await invoke('script_events'))`.
- **Auto-scroll:** follows the bottom only while `shouldStick` was true before the update.

- [ ] **Step 1: Write the failing tests:**
  - `blocks_split_on_blank_lines`: `"a\n\nb\n\nc"` gives `done` `["a\n\n","b\n\n"]` and `tail` `"c"`.
  - `fence_with_blank_lines_is_one_block` and `math_block_with_blank_lines_is_one_block`.
  - `unclosed_fence_is_tail`: `"x\n\n```rust\nfn a() {\n\n"` gives `tail` starting at the fence (Review focus 1).
  - `round_trip`: for the answer fixture, `done.join('') + tail === md`.
  - `sticks_only_near_bottom`: `shouldStick(960, 400, 1400)` is true and `shouldStick(500, 400, 1400)` is false (Review focus 2).
  - `renders_partial_math_without_throwing` (jsdom): `ChatView` with an answer ending in `"$$\\frac{1"` renders, and its text contains `\frac{1` (Review focus 1).
  - `renders_a_finished_run`: `ChatView` with the folded script shows "Think", 5 tool rows (`[data-row="tool"]`), the guard text "Not yet:", and an end line starting "Done in".
- [ ] **Step 2:** Run `npx vitest run src/chat`. Expected: FAIL.
- [ ] **Step 3:** Implement the files above.
- [ ] **Step 4:** Run `npx vitest run`. Expected: all pass (Tasks 3 and 4).
- [ ] **Step 5:** Run `npx tauri dev` and load `?mode=batched&rate=100&history=3`, then press Start. Expected:
  - the run streams in order;
  - the maths renders as KaTeX;
  - the three code blocks are highlighted once closed;
  - scrolling up mid-run is not undone.
  Take a screenshot at `?theme=light` and at `?theme=dark` (`screencapture -x -l <window id>`) and save both to `results/screens/`. Every surface, code block and maths block follows the theme (Review focus 5).
- [ ] **Step 6:** Commit: `spike: chat view, render modes, history`.

### Task 5: Trace view: synthetic trace, waterfall strip and virtualised ledger

**Files:**
- Create: `src-tauri/src/trace.rs`; `src/trace/TraceView.tsx`, `src/trace/waterfall.ts`, `src/trace/summary.ts`.
- Modify: `src-tauri/src/lib.rs`; `src/App.tsx` (the Trace tab loads `trace(5000)`).
- Test: `src-tauri/src/trace.rs` tests; `src/trace/waterfall.test.ts`, `src/trace/summary.test.ts`.

**Interfaces:**
- Produces:

```rust
#[derive(Clone, Debug, serde::Serialize)]
pub struct TraceRow { pub seq: u32, pub offset_ms: u64, pub kind: String /* model|tool|guard|end */, pub label: String, pub duration_ms: u64, pub tokens: u32, pub failed: bool }
pub fn trace_rows(n: usize) -> Vec<TraceRow>      // deterministic: a fixed-seed LCG, no rand crate
#[tauri::command] pub fn trace(n: u32) -> Vec<TraceRow>
```

```ts
export interface Bar { index: number; lane: 'model' | 'tool' | 'guard'; x: number; w: number; failed: boolean }
export function layoutBars(rows: TraceRow[], widthCss: number): Bar[];        // CSS pixels, w >= 1
export function hitTest(bars: Bar[], lane: Bar['lane'], xCss: number): number | null; // nearest bar within 3 px
export function summarize(rows: TraceRow[]): { wallMs: number; modelMs: number; toolMs: number; otherMs: number; failed: number; guards: number; tokens: number };
```

- **`trace_rows` pattern:** a model call, then 1-3 tool calls. Every 9th tool call fails, a guard row appears about every 200 rows, and the last row is `end`.
- **`TraceView`** follows the mockup's option C:
  - summary chips;
  - a "where the time went" bar from `summarize`;
  - a 3-lane waterfall strip on a `<canvas>` sized `width * devicePixelRatio` and redrawn on resize via `ResizeObserver`;
  - under it, a ledger virtualised with `@tanstack/react-virtual` (26 px rows: offset, status dot, label, duration bar, tokens).
  - Clicking the canvas runs `hitTest` and then `scrollToIndex` plus selection.

- [ ] **Step 1: Write the failing tests:**
  - Rust `trace_is_deterministic_and_shaped`: two calls are equal; the length is n; `offset_ms` never decreases; there is at least one failed tool and at least one guard; the last row is `end`.
  - `bars_fit_the_width`: for 5,000 rows at 800 px, every bar has `0 ≤ x` and `x + w ≤ 800`, `w ≥ 1`, and there is one bar per non-`end` row.
  - `hit_test_finds_the_bar_under_the_pointer`: given bars, a click at a bar's `x + w/2` in its lane returns its index; 10 px away from every bar returns `null`. The same holds when the canvas backing store is 2× (`layoutBars` never sees `devicePixelRatio`) (Review focus 4).
  - `summary_adds_up`: `modelMs + toolMs + otherMs === wallMs` on a hand-made 5-row trace, with the right failed, guard and token counts.
- [ ] **Step 2:** Run `cargo test` and `npx vitest run src/trace`. Expected: FAIL.
- [ ] **Step 3:** Implement the items above.
- [ ] **Step 4:** Run both test commands. Expected: all pass.
- [ ] **Step 5:** In `npx tauri dev`, open the Trace tab. Expected: chips, time bar, strip and ledger appear. Clicking a red bar scrolls the ledger to a failed row and selects it. Resizing the window keeps the bars crisp and clickable.
- [ ] **Step 6:** Commit: `spike: trace view`.

### Task 6: The measurement harness

**Files:**
- Create:
  - `src/measure/frameMeter.ts`, `src/measure/scenarios.ts`;
  - `scripts/measure.sh`, `scripts/summarize.py`, `scripts/test_summarize.py`.
- Modify: `src-tauri/src/lib.rs` (commands `spike_config`, `save_result`, `finish`); `src/App.tsx` (auto mode).
- Test: `src/measure/frameMeter.test.ts`, `scripts/test_summarize.py`.

**Interfaces:**
- Produces:

```ts
export interface FrameStats { frames: number; p50: number; p95: number; p99: number; max: number; over50: number; over100: number; durationMs: number }
export function frameStats(deltasMs: number[]): FrameStats;   // nearest-rank percentiles
export function createFrameMeter(now?: () => number, raf?: (cb: FrameRequestCallback) => number): { start(): void; stop(): FrameStats };
```

```rust
#[tauri::command] fn spike_config() -> serde_json::Value   // {"auto": env SPIKE_AUTO == "1"}
#[tauri::command] fn save_result(line: String) -> Result<(), String>  // appends to concat!(env!("CARGO_MANIFEST_DIR"), "/../results/frames.jsonl")
#[tauri::command] fn finish(app: tauri::AppHandle)          // app.exit(0)
```

- **Scenarios, in order:**

| Id | What | Mode | Rate (tok/s) | History |
|---|---|---|---|---|
| s1 | stream | naive | 100 | 0 |
| s2 | stream | batched | 100 | 0 |
| s3 | stream | naive | 100 | 30 |
| s4 | stream | batched | 100 | 30 (**the gated one**) |
| s5 | stream | batched | 300 | 30 |
| t1 | trace scroll | | | |

- **t1:** scroll the 5,000-row ledger top to bottom at 40 px per frame by setting `scrollTop` in a `requestAnimationFrame` loop; also **gated**.
- **Each scenario:**
  - It resets the view, waits 1 s idle, starts the meter, and stops it on `End` (streams) or at the bottom (t1).
  - It then saves one JSON line: `{id, startedMs, endedMs, stats, complete}` (epoch ms).
  - `complete` is true when the final `answer` equals the answer fixture exactly (Review focus 3; the fixture text comes from `script_events`). For t1 it is always true.
- **Auto mode:** with `SPIKE_AUTO=1`, the app runs all six scenarios, then calls `finish`.
- **`measure.sh`:**
  1. Record the pids of `com.apple.WebKit.*` processes.
  2. Launch `src-tauri/target/release/labmate-ui-spike` with `SPIKE_AUTO=1`.
  3. After 3 s, the tracked set is the app pid plus the WebKit pids that weren't there before.
  4. Every 0.5 s, append `epoch_ms,pid,cpu,rss_kb` for the tracked set to `results/cpu.csv` (`ps -o %cpu=,rss= -p`), until the app exits.
  5. Then run `summarize.py`.
- **`summarize.py results/`:** joins `frames.jsonl` with `cpu.csv` by each scenario's time window. It writes `results/summary.md`, a table of: id, frames, p50, p95, p99, max, >50 ms, >100 ms, complete, mean CPU % (summed over pids per sample), peak CPU %, peak RSS MB. It marks s4 and t1 PASS or FAIL against the Global constraints thresholds.

- [ ] **Step 1: Write the failing tests:**
  - `frame_stats_on_known_deltas`: for `[10×16, 1×60, 1×120]`, check frames 12, p50 16, max 120, over50 2, over100 1; for an empty array, all zeros.
  - `meter_uses_injected_clock`: a fake clock and raf give 3 frames 16 ms apart, so `stop().frames === 3`.
  - `test_summarize.py::test_joins_windows_and_marks_pass`: two hand-written scenarios and CPU rows. Only rows inside each window are averaged. s4 with p95 19 / max 90 / over50 2 / complete → PASS; with `complete: false` → FAIL.
- [ ] **Step 2:** Run `npx vitest run src/measure` and `python3 -m pytest scripts`. Expected: FAIL.
- [ ] **Step 3:** Implement the items above.
- [ ] **Step 4:** Run both. Expected: all pass. Then run `npx tauri build --no-bundle` and `bash scripts/measure.sh` once. Expected: the app runs the six scenarios without a hand on it, exits, and `results/summary.md` has 6 rows.
- [ ] **Step 5:** Commit: `spike: measurement harness`.

### Task 7: Measure, Zach's look, results note

**Files:**
- Create in the Labmate repo (branch `labmate-ui`): `docs/superpowers/results/2026-12-06-labmate-ui-u0.md`. The date is the day it's written.

- [ ] **Step 1:** Ask Zach to quit Safari, Mail and other WebKit apps and leave the Mac on power. Then run `bash scripts/measure.sh` three times, keeping each `summary.md` as `summary-1.md` to `summary-3.md`.
- [ ] **Step 2:** Zach's look.
  - Run `npx tauri dev` at `?mode=batched&rate=100&history=30`. He presses Start, scrolls up and down during the run, then opens Trace and scrolls and clicks the strip.
  - Ask him: "Did you see any stutter or jank?" Record his words.
- [ ] **Step 3:** Decide:
  - **PASS:** s4 and t1 pass in all three runs, and Zach saw no stutter.
  - **FAIL on numbers or his look:** stop. The design says this comes back to Zach.
  - **Naive also passes s3:** record that batching wasn't needed but stays in the real app as headroom.
  - **Naive fails:** record that batching is required.
- [ ] **Step 4:** Write the results note:
  - versions actually used (with any deviation from the pins);
  - the Mac (M3, 60 Hz);
  - the three summary tables;
  - Zach's words;
  - the verdict;
  - the rows to compare against at step W, which is these numbers on a CPU-only Windows laptop;
  - the light and dark screenshots, copied in next to the note.
- [ ] **Step 5:** Commit in Labmate, staging the note and the screenshots by exact path: `docs: Labmate UI U0 render spike results`. In the spike repo, commit `results/`.
