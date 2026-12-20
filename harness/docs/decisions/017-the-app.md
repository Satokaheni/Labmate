# 017: The desktop app (UI step U1)

Date: 2026-12-19

## Question

U1 is a Mac desktop app for chatting with this harness. Runs stream live, can be stopped and approved, and reopen after a restart. It is a Tauri 2 app in [`app/`](../../../app/README.md) that links the harness crates and runs the agent in its own process.

How should it build its agent, show a run, recover, queue, quit and start for the first time? Calls A-K below are the choices its plan made.

**Who decided what.**
- The picks in calls A-K are mine (the assistant's). The owner approved the plan that holds them, as a whole, on 2026-12-19: "Approve, build it".
- The changes under "Changes made during the build" are mine too. The build log records no separate approval for them. Numbers such as R50 are that log's rulings; the log is kept locally, not in the repo.

**Where the rest comes from.**
- The second view is an independent reviewer on another model (Sonnet), which never saw my picks.
- What DeepSeek's harness (DS), prime-agent (PA) and Claude Code (CC) do comes from reading their docs and source, read-only, on 2026-12-19. "Not known" means the reading didn't find it. PA has no GUI app, so its answers are about its terminal UI, its CLI and its daemon.

## What the three harnesses do, and the calls

### A. Building the agent

- Options: move the CLI's agent setup into `lm-core`; move it into a new crate.
- DS: one path for every front end. A launcher boots a named profile (`web`, `headless`, `sdk`, `acp`). The desktop app starts a private host that calls the same profile runner as the CLI.
- PA: the terminal UI and the CLI connect to a local daemon. The headless print and JSON modes run the engine in their own process.
- CC: the desktop app's Code tab runs the same agent as the CLI. They share settings files, but not sessions.
- Second view: the same move, into a new crate. That changes `Cargo.lock`, which the design wants left alone.
- Pick: setup moves from `lm-cli` to `lm_core::setup`, so the app and the CLI build the same agent. `lm-core` already had every dependency, so no Cargo file changes.

### B. What the view is sent

- DS: typed durable events, plus a separate stream of the reply in progress. The client publishes stream updates after three animation frames. A reopened session is rebuilt from the durable events. The server's batching interval is not known.
- PA: typed JSON frames, with deltas gathered for 50 ms. A client that reattaches gets a snapshot, then replayed events. The snapshot and the live events look like two different sources (inferred from its contract).
- CC: its SDK sends one complete message per finished content block, and raw stream events on request. No batching interval is documented. How the desktop view is fed is not known.
- Second view: the same as the pick.
- Pick: one Rust mapper makes typed `UiEvent`s for live and reopened chats alike. It never sends the history inside a `model_request`, and it cuts tool output at 4,000 characters.

### C. Between messages

- Options: keep the agent in memory; keep nothing and rebuild.
- DS: the model's history is derived from the session log on every request. A model key saved in its settings works at once, without a restart.
- PA: a worker keeps live state per session in memory (inferred from its code). New credentials are used on the session's next request. No general rule for config edits was found.
- CC: the conversation is written to a JSONL file and resumed from it. Settings files are watched, and most edits reach a running session. Some keys are read once, at session start.
- Second view: keep it in memory. Its own fifth risk, config edits that don't reach a running app, goes away with this pick.
- Pick: nothing is kept. Each message resumes the conversation from the store and reads the config again.

### D. Catching up after lag or a reload

- DS: the client follows first and loads the page after. It repairs gaps from a page of stored events.
- PA: a cursor per session. On reconnect, a complete replay is applied; a partial or missing one is replaced by the snapshot.
- CC: not known.
- Second view: the same as the pick.
- Pick: one recovery path for both. Replay the running turn from the store, then go live.

### E. A message typed during a run

- DS: it is queued, or steers the run. If a turn ends before its first step, through a failure or a Stop that keeps the queue, the messages it had taken go back to the head of the queue. A message that keeps failing stays there.
- PA: it can be queued, steer, or follow up. An abort parks the queue, and a plain prompt is refused until something resumes it. What happens after a failure is not known.
- CC: a queued message reaches the model after the current tool calls, in the same turn. Esc stops the turn, and the queued messages are sent next. What happens after a failed run is not known.
- Second view: the same rule as the pick. My first version also sent the queue after `blocked`; I took this one instead.
- Pick: a queued message goes only after a run ends `done`. After a stop, a block or a model error it returns to the input box. The design says it "goes once the run ends", so this narrows it.

### F. Long chats

- DS: neither full virtualisation nor `content-visibility` in the chat. It loads history in windows of whole turns. While a reply streams, only the last two Markdown blocks are parsed again.
- PA: a terminal UI. It limits how often it draws, and writes the transcript in bounded chunks.
- CC: its fullscreen mode draws only the messages on screen. Its classic mode keeps the terminal's own scrollback.
- Second view: the same as the pick.
- Pick: finished runs get `content-visibility: auto`, and the chat isn't virtualised. The render spike (U0) measured about a quarter of the WebKit CPU with it. **Withdrawn during the build;** see below.

### G. Parts that don't work yet

- DS, PA and CC: not covered in the notes.
- Second view: the same, plus a small Settings window with only the theme in it.
- Pick: the Trace tab, Runs, Settings and the right panel stay hidden until they work. The theme switch sits at the foot of the sidebar.

### H. First launch with no config

- DS: the web guide sends you to Settings to enter a key, and an empty model list says "No models available." The desktop app has a welcome flow before its main window.
- PA: a first-run flow in the terminal, with a login and a provider picker.
- CC: it asks you to log in on first use. What its desktop app shows with no model is not known.
- Second view: the same, and also offer to create a config from defaults. Left out: a copy would drift from the config the benchmark reads.
- Pick: a setup screen asks for the config folder, and the app remembers it. The app never writes a config.

### I. Quitting during a run

- DS: it asks only when tasks are running, queued or scheduled. Closing the window just hides it, and the tasks go on.
- PA: agents behind the daemon keep running when the terminal disconnects, and can be reattached.
- CC: in the CLI, Ctrl+C interrupts and a second press exits. In the desktop app, an interrupted turn resumes when the session is reopened.
- Second view: this pick was its suggestion.
- Pick: quitting asks first, then stops the run and waits for the save.

### J. Checking the model before a message

- DS: no check before sending was found. A failure shows in the run.
- PA: no check was found. A login failure shows afterwards.
- CC: no check was found in the pages read. There is a `/doctor` command that checks the setup.
- Second view: it asked for a probe, and for a Retry that doesn't repeat the message.
- Pick: the model is checked before a message is sent. If nothing answers, no turn starts: a banner offers Retry, and the text stays in the box.

### K. Branch

- DS, PA and CC: not covered in the notes.
- Second view: the same split.
- Pick: the branch `labmate-app`, cut from `labmate-rs`. The harness changes are one task that touches only `harness/`, so they can merge alone.

## Changes made during the build

Each one changes, narrows or adds to a call above.

**What the view may claim**
- **Call F is withdrawn (R50).** WebKit has no scroll anchoring, so with `content-visibility` a scroll upwards jumped by hundreds of pixels. The speed gate decides whether long chats need another answer. Until then they draw more slowly.
- **A view that missed something says so (R25, R30).** A pump that still owes events when a run ends sends `Incomplete` before `RunClosed`, and the view tells the reader to reopen the chat. After about 3 seconds of failed reads it sends `Incomplete` early and goes on live, because holding events back could hide an open approval behind one damaged row.
- **`facts` is null for a call that never ran (R56, R63).** Empty facts mean the call was cut off. Without the difference, a row could report an outcome for a command that never started.
- **A tool row claims only what happened (R37, R43, R44, R46).**
  - A call that never started reads as not run, and one with no result as "no result recorded".
  - A call waiting for approval reads "Wants to run". The harness stores `tool_call` before it asks, so that event alone would look like a running command.

**Approvals**
- **An answer names the question it was given to, not just an id (R29, and the input box's review).**
  - The answer carries the command the card showed, and the engine refuses it if the waiting command differs.
  - In the view, an answer belongs to the exact question on screen.
  - Why: a server can reuse a call id, and in review a double click on one card also approved the next command, which nobody had read.

**The input box and the window**
- **The store's draft is the only draft (R57).** It is written on every change. Keeping a second copy in the text box was the root of four review findings: text sent to the wrong chat, lost, or repeated.
- **The setup screen shows only until the window has been set up once (R69).** Later config trouble shows in the input box's banner. With the plan's rule, a half-edited `harness.toml` hid a running chat, its Stop button and its approval card.
- **Maths is decided inside the Markdown parser (R55, R62, R66).**
  - Two attempts to fix maths after parsing each damaged other text.
  - A single `$` follows Pandoc's rule, so prices and shell variables stay text.
  - `\[…\]` is maths when it holds a LaTeX command, or an operator and fewer than two ordinary words.
- **The block still streaming is drawn as Markdown (R47, R54),** parsed less often as it grows. Plain text would show raw fences and table pipes, then jump.

**The engine**
- **A new chat's row is created before its run (R24).** A pump that fell behind before its first event could not find its turn otherwise.
- **Dock > Quit and logging out don't ask (R34).** They still stop the runs and wait for the save, for at most 5 seconds. Asking there needs Objective-C code in the window library. This narrows call I.
- **A Finder launch takes the login shell's environment, not only its PATH (R33).** With PATH alone, a key exported in `.zshrc` never reached the app, and commands behaved differently from `labmate chat`. DS's desktop app also reads the login shell's environment.
- **Config errors are worded so that they don't show a key pasted into the wrong place (R45).** So an error in `models.toml` doesn't name the model. One gap is accepted: a key in capitals typed into `api_key_env` looks like a variable's name, and can be shown.

## Consequences

**For the harness**
- `labmate run`, `labmate chat` and the benchmark behave as before. The request body and the `config_hash` were identical before and after the harness change, so no benchmark run was made for it.
- The app and the CLI use the same store and config by default. A chat started in one can be continued in the other. If both continue it at once, the later save is skipped and the app says the turn wasn't saved (decision [015](015-s2-5-app-seams.md), call B).

**What S4 and the next UI steps can build on**
- **`lm_core::setup`** builds an agent for any front end.
- **New harness seams:** `Delta::ToolCallArgs` streams a call's arguments, `finish::AnswerStream` decodes the answer from them, `RunResult::saved` says whether the turn was kept, and `Store::turns` lists a conversation's turns.
- **`Sessions`** (`app/src-tauri/src/sessions.rs`) starts, stops, answers and follows runs, and knows nothing of Tauri. It can be tested without a window.
- **`UiEvent`** is the one list of what a view can draw. A new kind of event is added in Rust, and its TypeScript type is generated.
- **Replay** plays recorded runs through the real view with no model, in the app's window or in a plain browser. New rows can be built and photographed that way.

**What they will have to change**
- S4's background jobs can't outlive the app as it stands: quitting stops every run, and a conversation has one run at a time.
- A panel with a tool's full output needs its own way to read it. The events carry only the first 4,000 characters; the store has the rest, up to its own cap.

**Left out on purpose**
- The Trace tab, the Runs page, Settings and the right panel (call G), and starter chips in an empty chat, which wait for U3.
- Virtualising the chat (call F). The speed gate decides.
- Creating or editing a config from the app (call H).
- A question on Dock > Quit and on logging out (R34).

## Measurement

**The app against the CLI, done.** With the same goal, model, config and folder, both in Full access, the app and the `labmate` command send a mock model server the same requests, byte for byte. They also store the same events and `config_hash`, apart from ids and times. This holds for one turn and for two turns in one conversation. `app/src-tauri/tests/same_as_cli.rs` checks it, and `app/check.sh` runs it.

**Not done when this was written:**
- the speed gate: the release build, replaying 100 tokens/s under 30 finished turns, with a p95 frame of at most 20 ms, none over 100 ms, and at most 3 over 50 ms;
- a real run with a model, from Finder.

Their results belong in `docs/superpowers/results/`, in a file that ends in `labmate-ui-u1.md`.
