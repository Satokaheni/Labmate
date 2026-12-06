# Labmate UI U0 render spike: results

- Date: 2026-12-06. Runs 11:22-11:51 CST (17:22-17:51 UTC); Zach's look right after.
- Plan: `docs/superpowers/plans/2026-12-06-labmate-ui-u0-render-spike.md`. Spec: `docs/superpowers/specs/2026-12-05-labmate-ui-design.md` (build-order row U0).
- Spike code: `~/Work/labmate-ui-spike` at `61271d9` (local git, never pushed). Raw results are in its `results/` folder (`README.md` there says what each file is).

## Verdict: PASS

- **Numbers.** The two gated scenarios pass in all three valid runs:
  - s4 is batched mode at 100 tokens/s with 30 earlier runs above the live one.
  - t1 scrolls a 5,000-row trace.
  - Both had p95 frame times of 17-18 ms. The worst single frame was 38 ms, and no frame went over 50 ms.
  - The gate was: p95 at most 20 ms, no frame over 100 ms, at most 3 frames over 50 ms, and the answer complete.
- **Zach's look,** on the release build with the s4 settings. His words: "No stutter".
- **Batching is needed, but only just.**
  - The plan sets no bar for naive mode (one view update per event, scenario s3). This note judges it by s4's gate.
  - s3's p95 was 21, 21 and 20 ms, so it fails in runs 2 and 3 and passes at exactly 20 ms in run 4. Its worst frames and its counts over 50 ms stay within the gate.
  - The margin is 1 ms, and frame times are whole milliseconds. The practice run backs the call: s3 reached 38 ms there (see below).
  - Zach looked at batched mode only.
  - "Naive" here still memoises the finished history: `RunBlock` is memoised in both modes. So s3 measures one update per event for the live run only. A build that re-rendered everything on every event would do worse than s3.
  - Batching clears the bar in every run, so it stays in the real app.

| Gated scenario | Run 2 (reversed order) | Run 3 | Run 4 | Result |
|---|---|---|---|---|
| s4 p95 / worst frame / frames > 50 ms | 18 / 27 / 0 | 18 / 24 / 0 | 17 / 38 / 0 | PASS ×3 |
| t1 p95 / worst frame / frames > 50 ms | 18 / 29 / 0 | 18 / 24 / 0 | 18 / 31 / 0 | PASS ×3 |

## What ran

Four unattended runs of the release binary (`SPIKE_AUTO=1 bash scripts/measure.sh`). Each run covered eight scenarios with the Mac on AC power, kept awake with `caffeinate`.

| id | What it is | Gated |
|---|---|---|
| s1 | naive, 100 tok/s, no history | no |
| s2 | batched, 100 tok/s, no history | no |
| s3 | naive, 100 tok/s, 30 earlier runs | no |
| s4 | batched, 100 tok/s, 30 earlier runs | **yes** |
| s5 | batched, 300 tok/s, 30 earlier runs | no |
| t1 | Trace tab, scroll 5,000 rows to the bottom | **yes** |
| s4c | s4 with `content-visibility: auto` on every finished run | no (recorded only, R19) |
| s4m | s4 with the maths removed from the history answers | no (recorded only, R19) |

- **Run 1 is INVALID and replaced.** The window lost focus as the run started. Its first scenario has a 19.4-second frame gap, which means the window was hidden or covered. s1 to s4c were not visible and focused, so the harness marked them INVALID; s4m was valid. The cause wasn't recorded. Run 4 replaced it in the same order (ruling R21), and its files are kept in `results/run-1/`.
- **Order made no visible difference.** Run 2 went through the scenarios in reverse (s4m first, s1 last). Its s4 p95 was 18 ms, against 18 and 17 ms in the default-order runs.
- **Zach's look.** He used the release binary with `SPIKE_QUERY="mode=batched&rate=100&history=30"` instead of the plan's `npx tauri dev` with a query string (ruling R20: the dev window can't be given a query string).
  - The next two points are the account of the session that ran the spike; they aren't logged anywhere else. He was asked to press Start, scroll up and down during the run, then open Trace, scroll it, and click the waterfall strip.
  - Before the look he was told three things are by design and are not stutter: the last paragraph shows as raw markdown until it finishes, then pops into formatted text; the end line always reads 42 s; and the Think excerpt can start mid-word.

## The Mac and versions

- **Mac:** MacBook Air 13-inch, Apple M3 (`Mac15,12`). Built-in 2560 × 1664 display at 60 Hz. The rate wasn't read from the system: this Air's panel has a fixed 60 Hz rate, and the p50 frame time of 17 ms matches one 60 Hz frame. macOS 26.6.2.
- **Versions:** all exactly as pinned in the plan, with no deviation:

| Package | Version |
|---|---|
| tauri / tauri-build | 2.13.0 / 2.8.0 |
| @tauri-apps/cli / @tauri-apps/api | 2.13.0 / 2.13.0 |
| react / react-dom | 19.3.1 / 19.3.1 |
| vite / @vitejs/plugin-react | 8.4.1 / 6.3.1 |
| typescript | 7.0.2 |
| react-markdown / remark-gfm / remark-math / rehype-katex / katex | 10.1.0 / 4.0.1 / 6.0.0 / 7.0.1 / 0.19.1 |
| shiki | 4.6.0 |
| @tanstack/react-virtual | 3.14.32 |
| vitest / jsdom / @testing-library/react | 5.1.2 / 31.0.1 / 16.3.3 |

- **Not pinned by the plan:** rustc 1.99.1 (Homebrew), Node 26.3.0, tokio 1.54.1, serde 1.0.229.

## The three valid runs side by side

Each cell gives runs 2 / 3 / 4.
- CPU is `ps` %cpu, a decayed average on macOS, so treat it as a relative signal only, never a gate (ruling R16).
- WebContent is WebKit's page process, which does layout and paint.
- Peak RSS is summed over the app and its WebKit processes. One process runs all eight scenarios, and its memory grows over the run. So this column reflects where a scenario sits in the run, not the scenario itself (see point 5 below).

| id | p95 ms | worst frame ms | frames > 50 ms | WebContent CPU % | app CPU % | GPU process CPU % | peak RSS MB |
|---|---|---|---|---|---|---|---|
| s1 | 20 / 19 / 19 | 40 / 41 / 36 | 0 / 0 / 0 | 26.9 / 31.4 / 35.3 | 3.4 / 2.6 / 4.5 | 6.9 / 6.1 / 9.1 | 658 / 580 / 573 |
| s2 | 20 / 18 / 17 | 87 / 40 / 49 | 1 / 0 / 0 | 9.8 / 6.2 / 13.8 | 4.2 / 2.2 / 5.6 | 7.5 / 5.2 / 11.6 | 890 / 597 / 572 |
| s3 | 21 / 21 / 20 | 53 / 36 / 36 | 1 / 0 / 0 | 73.1 / 77.4 / 68.9 | 3.6 / 4.1 / 3.5 | 16.0 / 18.3 / 14.9 | 891 / 884 / 800 |
| **s4** | 18 / 18 / 17 | 27 / 24 / 38 | 0 / 0 / 0 | 56.9 / 64.5 / 55.7 | 3.4 / 4.0 / 3.5 | 14.3 / 18.4 / 14.1 | 848 / 929 / 878 |
| s5 | 18 / 19 / 18 | 31 / 94 / 33 | 0 / 7 / 0 | 57.2 / 64.3 / 59.1 | 4.3 / 5.0 / 4.5 | 15.2 / 19.1 / 15.4 | 800 / 948 / 908 |
| **t1** | 18 / 18 / 18 | 29 / 24 / 31 | 0 / 0 / 0 | 14.6 / 9.9 / 16.5 | 3.2 / 2.4 / 3.5 | 11.5 / 8.0 / 13.2 | 745 / 920 / 959 |
| s4c | 17 / 18 / 18 | 23 / 22 / 23 | 0 / 0 / 0 | 10.2 / 16.3 / 20.7 | 2.5 / 4.3 / 5.3 | 6.3 / 10.5 / 13.5 | 717 / 901 / 960 |
| s4m | 17 / 18 / 18 | 94 / 35 / 83 | 6 / 0 / 5 | 8.3 / 15.6 / 18.7 | 2.5 / 5.3 / 6.7 | 6.2 / 13.3 / 16.6 | 542 / 912 / 962 |

Every run's full table, with the per-phase frame times, is in the appendix.

## What else the numbers say

1. **The evidence points to WebKit rendering the history, mostly its maths.**
   - WebContent CPU by scenario (a relative signal, per R16):
     - s2 (no history): 6-14%;
     - s4 (30 earlier runs): 56-65%;
     - s4c (finished runs skipped while off-screen): 10-21%;
     - s4m (history without maths): 8-19%.
   - The strongest evidence is s4c. Its React tree is the same as s4's; `content-visibility` only changes what the browser lays out and paints. Yet CPU drops almost to s2's level.
   - A test pins that the finished history doesn't re-render on live events, so React's per-frame work shouldn't depend on the history.
   - React itself wasn't measured in these runs. Its JavaScript runs inside WebContent, so it's part of that column. App CPU covers the Rust side.
   - s4m points to the maths.
   - Other sources: the final whole-spike review estimated about 52,000 history elements and about 6,800 KaTeX layers. A `sample` of WebContent during s4 from a fix-wave diagnostic run is in `results/diagnostic-0306/sample-s4.txt`.
2. **The margin is thin.**
   - The practice run (03:24 CST) used the same binary at the end of the fix wave. It failed s4 at p95 31 ms, with WebContent at about 92% CPU, and s3 reached 38 ms. Its table is in `results/practice-0324/summary.md`.
   - Today's runs on a quiet Mac passed. The cause of the difference was not recorded. Two possibilities, neither checked: the fanless Air had been building for hours and may have been running hot, and other sessions may have been using the CPU.
   - s4c held 19 ms even in the practice run.
   - The practice run and today's runs used the same binary. Earlier numbers came from a slightly different stream, so they aren't directly comparable. That includes the final review's p95 of about 30 ms for s4. Two things changed in the final fix wave:
     - tool pauses used to replay as bursts of 20-100 tokens, and are now about 2.6 s of real pauses;
     - the view used to re-pin to the bottom on every update, and now does so only when the height changes.

   | | s3 p95 | s4 p95 | s4 WebContent CPU % | s4c p95 |
   |---|---|---|---|---|
   | Practice (03:24 CST) | 38 | 31 (FAIL) | 91.9 | 19 |
   | Runs 2 / 3 / 4 | 21 / 21 / 20 | 18 / 18 / 17 | 56.9 / 64.5 / 55.7 | 17 / 18 / 18 |

3. **Open for U1, not decided here:** whether finished runs get containment (`content-visibility`, or virtualising the chat). Without it, long sessions depend on a cool, idle Mac. s4c shows what containment does, but it was recorded only, never gated. It matters most at step W, where a CPU-only laptop has the least room for the history's cost.
4. **Spikes outside the gate, with no recorded cause.** Frames over 50 ms showed up in scenarios that aren't gated:
   - s5 (300 tok/s) in run 3: 7 frames, worst 94 ms;
   - s4m in runs 2 and 4: 6 and 5 frames, worst 94 and 83 ms, even though its history is the lightest;
   - s2 in run 2: worst frame 87 ms;
   - s3 in run 2: worst frame 53 ms.

   Nothing explains them yet. s5 would have failed the "at most 3 frames over 50 ms" rule in run 3. Watch for these at W.
5. **Memory depends on position in the run, not on the scenario.** One app process runs all eight scenarios, and its summed memory mostly climbs as the run goes on. Run 2's last scenario, s1, fell back to 658 MB.
   - Run 4, in order: 573, 572, 800, 878, 908, 959, 960, 962 MB.
   - In run 2 (reversed), s2 has no history yet peaks at 890 MB because it runs seventh. s4m, run first, peaks at 542 MB.
   - Whole-run peak: 891, 948 and 962 MB in runs 2, 3 and 4, from a start of 542-580 MB.
   - Whether the growth is a leak or cache wasn't checked.
   - W should compare whole-run peaks, or run each scenario in a fresh process, before drawing conclusions about 8 GB laptops.

## Rows for step W

Step W runs the same eight scenarios on a CPU-only Windows laptop and compares against these numbers. The spec's W check is that the U1-U3 checks pass on a CPU-only Windows laptop, and that includes this speed check. Each value is the median of runs 2, 3 and 4. Peak RSS isn't per scenario (point 5): compare the whole-run peak of 948 MB, the median of 891, 948 and 962.

| id | p95 ms | worst frame ms | frames > 50 ms | WebContent CPU % |
|---|---|---|---|---|
| s1 | 19 | 40 | 0 | 31.4 |
| s2 | 18 | 49 | 0 | 9.8 |
| s3 | 21 | 36 | 0 | 73.1 |
| s4 | 18 | 27 | 0 | 56.9 |
| s5 | 18 | 33 | 0 | 59.1 |
| t1 | 18 | 29 | 0 | 14.6 |
| s4c | 18 | 23 | 0 | 16.3 |
| s4m | 18 | 83 | 5 | 15.6 |

- The frame meter, the scenarios and `summarize.py` don't depend on the platform.
- `measure.sh` is Mac-only: it finds WebKit processes with `ps` by name. W needs its own CPU sampler for the WebView2 processes (`msedgewebview2.exe`), and those CPU numbers won't be directly comparable to the `ps` columns here. Compare the frame numbers; use CPU only to see which scenarios cost more on the same machine.
- Frame gaps follow the display's refresh rate. The 20 ms p95 bar sits just above one 60 Hz frame (16.7 ms); on a 120 or 144 Hz laptop, p50 drops to that display's frame. W should record the refresh rate and judge p95 against the same 20 ms bar, unless W's design check changes it.

## Screenshots

These come from the built-in browser pane (the Vite dev server at 1280 × 820, light and dark), not from the Tauri window, because screen capture isn't permitted from the session that ran the spike (rulings R9, R11). They show the look; the measured build is the release binary.

| Chat, light | Chat, dark |
|---|---|
| ![Chat, light](2026-12-06-labmate-ui-u0-screens/chat-light-1280.jpg) | ![Chat, dark](2026-12-06-labmate-ui-u0-screens/chat-dark-1280.jpg) |

| Trace, light | Trace, light, row selected | Trace, dark |
|---|---|---|
| ![Trace, light](2026-12-06-labmate-ui-u0-screens/trace-light-1280.jpg) | ![Trace, row selected](2026-12-06-labmate-ui-u0-screens/trace-light-selected.jpg) | ![Trace, dark](2026-12-06-labmate-ui-u0-screens/trace-dark.jpg) |

Narrow window: ![Chat, light, narrow](2026-12-06-labmate-ui-u0-screens/chat-light-narrow.jpg)

## Calls that shape these results

Every call is listed in the appendix, because the execution ledger is scratch that gets deleted when the work finishes. These are the ones a reader of the numbers needs:
- **R10:** the Think row's text is generated filler, and the event is named `Think`.
- **R15:** a scenario counts only while the window is visible and focused; otherwise it's INVALID.
- **R16:** CPU is a relative signal, not a gate.
- **R17:** each scenario waits until the page settles before the meter starts.
- **R18:** a scenario error is a FAIL.
- **R19:** s4c and s4m are recorded only.
- **R20:** the look used the release binary with `SPIKE_QUERY`.
- **R21:** run 1 was replaced by run 4.

## Appendix: every call made while running the plan

Each call says what was decided, why, and what it costs if wrong. They are copied from the execution ledger, which is deleted when the work finishes.

- **R1:** Task 1's review started from the untouched scaffold commit, so the reviewer judged the pins, tokens and shell, not generated code. If wrong: scaffold defects go unreviewed (low risk).
- **R2:** Review packages left out `package-lock.json` and `Cargo.lock`: thousands of churn lines with no review value. If wrong: a bad transitive pin goes unseen (low; build and tests catch it).
- **R3:** `run_script` emits each paced item after one period, so N items take N/rate seconds. That matches the test's 2.0-2.2 s bound.
- **R4:** Task 6 could add a small control surface (reset, start, a promise for End, the trace scroll element), because the plan names the behaviour, not the hook.
- **R5:** jsdom tests use a hand-built sample event list (`src/run/sampleRun.ts`), because jsdom can't call Tauri. If wrong: the sample drifts from the Rust script; Task 6 checks the real stream end to end.
- **R6:** The TypeScript `TraceRow` mirror lives in `src/trace/types.ts`.
- **R7:** Task 6 was built in one go but committed in two parts (the in-page harness, then the scripts), as the independent view asked for a mid-point check.
- **R8:** Task 7 was run by the controller because it needs Zach, after the final review; this note got its own review.
- **R9:** Screen capture isn't permitted from the session. Visual checks used the browser pane, and the native window was checked by Zach's look. If wrong: a rendering difference only in WebKit's native window shows up late.
- **R10:** The Think row uses generated filler text (`filler(n_tokens, seed)`), and the event was renamed from `Reasoning` to `Think`. Two builders were stopped by an API safeguard while writing a reasoning fixture, and the renderer only needs text of the right size. If wrong: nothing for the measurement, since the token counts and pacing are the same.
- **R11:** Outside Tauri, the app replays the sample events with timers (a browser fallback), so the look can be checked in the browser pane. The native screenshots were replaced by browser-pane screenshots in light and dark.
- **R12:** Once a run ends, batched mode renders the tail as a finished markdown block.
- **R13:** The chat column keeps its 680-880 px clamp, plus `max-width: 100%` so it never overflows.
- **R14:** The Trace tab gets the same browser fallback: a small TypeScript row generator, used only for the visual check. The measured path is Rust's `trace(5000)`.
- **R15:** A scenario counts only while the window is visible and focused (WKWebView throttles hidden windows). Each line records `visible`; if it's false, the scenario is INVALID.
- **R16:** CPU stays as `ps` sampling and is a relative signal, not a gate.
- **R17:** Before the meter starts, each scenario waits at least 1 s and until 30 frames in a row are each under 20 ms (cap 10 s, recorded as `settled`).
- **R18:** A scenario error is a FAIL, checked first.
- **R19:** s4c and s4m were added as recorded-only scenarios; s4 stays the gate, unchanged.
- **R20:** Zach's look used the release binary with `SPIKE_QUERY`, because `tauri dev` can't be given a query string.
- **R21:** Run 1 (INVALID) was replaced by run 4 in the same order. Run 1's files are kept and not used for the verdict.
- **Parked at the final review, all deferred:**
  - the scroll-drop check has zero tolerance (it fails loudly, with a reason);
  - late growth from highlighting or KaTeX can leave the view off the bottom (it shows as INVALID);
  - small keyboard and wheel quirks (cosmetic).

  The rule for the first two was to re-run an INVALID run in Task 7, which is what R21 did.

## Appendix: full summaries of runs 2, 3 and 4

These are copied from `results/summary-2.md` to `summary-4.md` in the spike repo.

### Run 2 (reversed order, 11:29-11:36 CST)


| id | frames | p50 | p95 | p99 | max | >50 ms | >100 ms | complete | settled | visible | followed | mean CPU % | app CPU % | WebContent CPU % | GPU CPU % | peak CPU % | peak RSS MB | result |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| s1 | 3173 | 17.0 | 20.0 | 23.0 | 40.0 | 0 | 0 | true | true | true | true | 37.6 | 3.4 | 26.9 | 6.9 | 100.5 | 658 | recorded |
| s2 | 3174 | 17.0 | 20.0 | 23.0 | 87.0 | 1 | 0 | true | true | true | true | 21.9 | 4.2 | 9.8 | 7.5 | 37.0 | 890 | recorded |
| s3 | 3143 | 17.0 | 21.0 | 24.0 | 53.0 | 1 | 0 | true | true | true | true | 93.0 | 3.6 | 73.1 | 16.0 | 145.8 | 891 | recorded |
| s4 | 3175 | 17.0 | 18.0 | 19.0 | 27.0 | 0 | 0 | true | true | true | true | 74.8 | 3.4 | 56.9 | 14.3 | 111.4 | 848 | PASS |
| s5 | 1164 | 17.0 | 18.0 | 21.0 | 31.0 | 0 | 0 | true | true | true | true | 76.9 | 4.3 | 57.2 | 15.2 | 121.1 | 800 | recorded |
| t1 | 3236 | 17.0 | 18.0 | 18.0 | 29.0 | 0 | 0 | true | true | true | n/a | 29.5 | 3.2 | 14.6 | 11.5 | 44.6 | 745 | PASS |
| s4c | 3172 | 17.0 | 17.0 | 18.0 | 23.0 | 0 | 0 | true | true | true | true | 19.3 | 2.5 | 10.2 | 6.3 | 38.3 | 717 | recorded |
| s4m | 3153 | 17.0 | 17.0 | 18.0 | 94.0 | 6 | 0 | true | true | true | true | 17.3 | 2.5 | 8.3 | 6.2 | 29.8 | 542 | recorded |

Gated: s4 and t1 (p95 <= 20 ms, max <= 100 ms, <= 3 frames > 50 ms, complete). INVALID = the window was not visible and focused at start or end, or blurred or changed visibility at any point in the metered window; for a stream, also when the view was not following the live run at End (followed false; the result says how often and first why it stopped following: wheel, key, touch, or scroll = scrollTop dropped with no input event). t1 also needs reachedBottom and scrollPx >= 100000. A scenario error is a FAIL.
s4c = s4 with content-visibility: auto on every finished run; s4m = s4 with the maths stripped from the history answers (the live run keeps its maths). Both are recorded only, never gated.
CPU = ps %cpu, a decayed average on macOS; a relative signal only, not a gate. Mean CPU is summed over the app and its WebKit pids; app / WebContent / GPU are each process's mean (pids.csv).

### Frame gaps by phase (stream scenarios)

p50 / p95 ms (frames), from the raw gaps; a frame's phase is the live run's last applied event when it ran: think, tool (tool calls, guard and their pauses), answer, idle (before the first event or after End).

| id | think | tool | answer | idle |
|---|---|---|---|---|
| s1 | 17.0 / 19.0 (1850) | 17.0 / 20.0 (100) | 17.0 / 21.0 (1210) | 17.0 / 21.0 (13) |
| s2 | 17.0 / 20.0 (1850) | 17.0 / 21.0 (103) | 17.0 / 20.0 (1206) | 17.0 / 18.0 (15) |
| s3 | 17.0 / 18.0 (1847) | 17.0 / 23.0 (101) | 17.0 / 23.0 (1181) | 17.0 / 24.0 (14) |
| s4 | 17.0 / 17.0 (1852) | 17.0 / 19.0 (100) | 17.0 / 18.0 (1209) | 16.0 / 18.0 (14) |
| s5 | 17.0 / 17.0 (642) | 17.0 / 19.0 (97) | 17.0 / 18.0 (410) | 17.0 / 31.0 (15) |
| s4c | 17.0 / 17.0 (1850) | 17.0 / 17.0 (100) | 17.0 / 17.0 (1208) | 16.0 / 18.0 (14) |
| s4m | 17.0 / 17.0 (1849) | 17.0 / 17.0 (100) | 17.0 / 18.0 (1190) | 16.0 / 18.0 (14) |

### Run 3 (11:36-11:43 CST)


| id | frames | p50 | p95 | p99 | max | >50 ms | >100 ms | complete | settled | visible | followed | mean CPU % | app CPU % | WebContent CPU % | GPU CPU % | peak CPU % | peak RSS MB | result |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| s1 | 3173 | 17.0 | 19.0 | 22.0 | 41.0 | 0 | 0 | true | true | true | true | 40.5 | 2.6 | 31.4 | 6.1 | 126.9 | 580 | recorded |
| s2 | 3174 | 17.0 | 18.0 | 19.0 | 40.0 | 0 | 0 | true | true | true | true | 13.9 | 2.2 | 6.2 | 5.2 | 24.8 | 597 | recorded |
| s3 | 3132 | 17.0 | 21.0 | 25.0 | 36.0 | 0 | 0 | true | true | true | true | 100.1 | 4.1 | 77.4 | 18.3 | 141.9 | 884 | recorded |
| s4 | 3175 | 17.0 | 18.0 | 19.0 | 24.0 | 0 | 0 | true | true | true | true | 87.3 | 4.0 | 64.5 | 18.4 | 136.6 | 929 | PASS |
| s5 | 1136 | 17.0 | 19.0 | 27.0 | 94.0 | 7 | 0 | true | true | true | true | 88.8 | 5.0 | 64.3 | 19.1 | 136.4 | 948 | recorded |
| t1 | 3236 | 17.0 | 18.0 | 19.0 | 24.0 | 0 | 0 | true | true | true | n/a | 20.6 | 2.4 | 9.9 | 8.0 | 34.3 | 920 | PASS |
| s4c | 3175 | 17.0 | 18.0 | 19.0 | 22.0 | 0 | 0 | true | true | true | true | 31.5 | 4.3 | 16.3 | 10.5 | 58.2 | 901 | recorded |
| s4m | 3174 | 17.0 | 18.0 | 19.0 | 35.0 | 0 | 0 | true | true | true | true | 34.7 | 5.3 | 15.6 | 13.3 | 55.7 | 912 | recorded |

Gated: s4 and t1 (p95 <= 20 ms, max <= 100 ms, <= 3 frames > 50 ms, complete). INVALID = the window was not visible and focused at start or end, or blurred or changed visibility at any point in the metered window; for a stream, also when the view was not following the live run at End (followed false; the result says how often and first why it stopped following: wheel, key, touch, or scroll = scrollTop dropped with no input event). t1 also needs reachedBottom and scrollPx >= 100000. A scenario error is a FAIL.
s4c = s4 with content-visibility: auto on every finished run; s4m = s4 with the maths stripped from the history answers (the live run keeps its maths). Both are recorded only, never gated.
CPU = ps %cpu, a decayed average on macOS; a relative signal only, not a gate. Mean CPU is summed over the app and its WebKit pids; app / WebContent / GPU are each process's mean (pids.csv).

### Frame gaps by phase (stream scenarios)

p50 / p95 ms (frames), from the raw gaps; a frame's phase is the live run's last applied event when it ran: think, tool (tool calls, guard and their pauses), answer, idle (before the first event or after End).

| id | think | tool | answer | idle |
|---|---|---|---|---|
| s1 | 17.0 / 18.0 (1849) | 17.0 / 19.0 (102) | 17.0 / 20.0 (1208) | 17.0 / 17.0 (14) |
| s2 | 17.0 / 18.0 (1850) | 17.0 / 19.0 (101) | 17.0 / 18.0 (1209) | 17.0 / 18.0 (14) |
| s3 | 17.0 / 18.0 (1849) | 17.0 / 18.0 (103) | 17.0 / 23.0 (1167) | 17.0 / 18.0 (13) |
| s4 | 17.0 / 18.0 (1850) | 17.0 / 18.0 (103) | 17.0 / 18.0 (1208) | 17.0 / 18.0 (14) |
| s5 | 17.0 / 18.0 (617) | 17.0 / 18.0 (99) | 17.0 / 21.0 (406) | 17.0 / 18.0 (14) |
| s4c | 17.0 / 18.0 (1850) | 17.0 / 19.0 (101) | 17.0 / 19.0 (1210) | 17.0 / 18.0 (14) |
| s4m | 17.0 / 18.0 (1848) | 17.0 / 18.0 (102) | 17.0 / 18.0 (1209) | 17.0 / 18.0 (15) |

### Run 4 (replaces run 1, 11:44-11:51 CST)


| id | frames | p50 | p95 | p99 | max | >50 ms | >100 ms | complete | settled | visible | followed | mean CPU % | app CPU % | WebContent CPU % | GPU CPU % | peak CPU % | peak RSS MB | result |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| s1 | 3173 | 17.0 | 19.0 | 20.0 | 36.0 | 0 | 0 | true | true | true | true | 49.6 | 4.5 | 35.3 | 9.1 | 122.1 | 573 | recorded |
| s2 | 3173 | 17.0 | 17.0 | 18.0 | 49.0 | 0 | 0 | true | true | true | true | 31.6 | 5.6 | 13.8 | 11.6 | 46.2 | 572 | recorded |
| s3 | 3164 | 17.0 | 20.0 | 24.0 | 36.0 | 0 | 0 | true | true | true | true | 87.6 | 3.5 | 68.9 | 14.9 | 128.7 | 800 | recorded |
| s4 | 3172 | 17.0 | 17.0 | 18.0 | 38.0 | 0 | 0 | true | true | true | true | 73.6 | 3.5 | 55.7 | 14.1 | 108.2 | 878 | PASS |
| s5 | 1163 | 17.0 | 18.0 | 22.0 | 33.0 | 0 | 0 | true | true | true | true | 79.2 | 4.5 | 59.1 | 15.4 | 117.1 | 908 | recorded |
| t1 | 3236 | 17.0 | 18.0 | 18.0 | 31.0 | 0 | 0 | true | true | true | n/a | 33.5 | 3.5 | 16.5 | 13.2 | 44.6 | 959 | PASS |
| s4c | 3175 | 17.0 | 18.0 | 19.0 | 23.0 | 0 | 0 | true | true | true | true | 40.1 | 5.3 | 20.7 | 13.5 | 53.3 | 960 | recorded |
| s4m | 3161 | 17.0 | 18.0 | 19.0 | 83.0 | 5 | 0 | true | true | true | true | 42.9 | 6.7 | 18.7 | 16.6 | 56.2 | 962 | recorded |

Gated: s4 and t1 (p95 <= 20 ms, max <= 100 ms, <= 3 frames > 50 ms, complete). INVALID = the window was not visible and focused at start or end, or blurred or changed visibility at any point in the metered window; for a stream, also when the view was not following the live run at End (followed false; the result says how often and first why it stopped following: wheel, key, touch, or scroll = scrollTop dropped with no input event). t1 also needs reachedBottom and scrollPx >= 100000. A scenario error is a FAIL.
s4c = s4 with content-visibility: auto on every finished run; s4m = s4 with the maths stripped from the history answers (the live run keeps its maths). Both are recorded only, never gated.
CPU = ps %cpu, a decayed average on macOS; a relative signal only, not a gate. Mean CPU is summed over the app and its WebKit pids; app / WebContent / GPU are each process's mean (pids.csv).

### Frame gaps by phase (stream scenarios)

p50 / p95 ms (frames), from the raw gaps; a frame's phase is the live run's last applied event when it ran: think, tool (tool calls, guard and their pauses), answer, idle (before the first event or after End).

| id | think | tool | answer | idle |
|---|---|---|---|---|
| s1 | 17.0 / 17.0 (1849) | 17.0 / 18.0 (101) | 17.0 / 20.0 (1210) | 17.0 / 17.0 (13) |
| s2 | 17.0 / 17.0 (1850) | 17.0 / 17.0 (100) | 17.0 / 17.0 (1209) | 16.0 / 18.0 (14) |
| s3 | 17.0 / 17.0 (1850) | 17.0 / 22.0 (98) | 17.0 / 22.0 (1203) | 17.0 / 21.0 (13) |
| s4 | 17.0 / 17.0 (1848) | 17.0 / 18.0 (101) | 17.0 / 17.0 (1209) | 17.0 / 18.0 (14) |
| s5 | 17.0 / 17.0 (641) | 17.0 / 23.0 (99) | 17.0 / 18.0 (409) | 17.0 / 33.0 (14) |
| s4c | 17.0 / 18.0 (1850) | 17.0 / 18.0 (101) | 17.0 / 18.0 (1209) | 17.0 / 17.0 (15) |
| s4m | 17.0 / 18.0 (1837) | 17.0 / 19.0 (101) | 17.0 / 18.0 (1208) | 17.0 / 17.0 (15) |
