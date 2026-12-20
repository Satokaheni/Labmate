# Labmate app

A desktop window for Labmate's harness. The app runs the harness in its own
process and shows each run as it happens.

It is built and checked on macOS only. Why it works the way it does is in
[decision 017](../harness/docs/decisions/017-the-app.md).

## What you need

- **Xcode Command Line Tools:** `xcode-select --install`.
- **Rust 1.94 or newer.**
- **Node:** 22 (from 22.22.2), 24 (from 24.15), or 26 and up. npm comes with it.
- **A model** to talk to: see [Running a model](#running-a-model). To look
  around without one, [replay a recorded run](#replaying-a-recorded-run).

## Build and run

Install the packages once, from `app/ui`:

```bash
cd app/ui
npm ci
```

Then run these from `app/ui`:

- `npm run tauri dev`: open the app with hot reload.
- `npm run tauri build -- --no-bundle`: a release build, without an installer.
  The program is `app/src-tauri/target/release/labmate-app`.
- `npm run tauri build -- --bundles app`: a release build as `Labmate.app`. The
  build prints where it put it.

To try the app with the config that comes with the repo:

```bash
LABMATE_CONFIG="$(git rev-parse --show-toplevel)/harness/config" npm run tauri dev
```

A program opened from Finder or with `open` doesn't get your terminal's
variables. Pass them with `--env`:

```bash
open --env LABMATE_CONFIG=/full/path/to/config /path/to/Labmate.app
```

## Using it

Choose a folder to work in, type a goal and press Enter. A chat keeps its folder.

| Key | What it does |
|---|---|
| Enter | sends |
| Shift+Enter | adds a line |
| Esc twice, quickly | stops the run |
| ↑ in an empty box | brings back your last message |
| `@` | finds a file in the folder |
| ⌘N | starts a new chat |

- **A message sent during a run waits in a queue.** It goes when the run ends
  `done`. After any other ending it returns to the input box.
- **Drafts and queued messages are not kept over a quit.** What was typed in a
  box, and what waits in a queue, is gone when the app closes.
- **Quitting during a run stops it,** and gives it up to 5 seconds to save.
  Closing the window and ⌘Q ask first. Dock > Quit and logging out don't.
  A signal (`kill`, Ctrl-C in the terminal that started the app, SIGHUP) stops the
  runs and the commands they started, then quits; a second signal quits at once.
  A force quit (SIGKILL) can't stop a running command, and nothing is saved for
  that turn: the command goes on running until it ends or you stop it yourself. The
  chat then shows the turn as cut off, and the model won't remember it.

## Choosing a config

The app needs a folder with `harness.toml` and `models.toml`. In this repo that
is `harness/config`. [The harness README](../harness/README.md#config) explains
the files.

On first launch the app looks in `~/.labmate/config`. If there is no
`harness.toml`, it asks for a folder and remembers your choice. It never writes to
the config folder. It reads the config again before every message, so an edit
counts from your next message on.

What wins, first to last:

| Setting | 1 | 2 | 3 |
|---|---|---|---|
| Config folder | `LABMATE_CONFIG` | the folder chosen in the app | `~/.labmate/config` |
| Store file | `LABMATE_STORE` | `~/.labmate/store/events.db` | |
| Model | the model menu | `default_model` in `harness.toml` | |
| Thinking budget | the model menu | the model's `turn_budget` | |
| Permission mode | the permission menu | `permission_mode` in `harness.toml` | `workspace-write` |

- `LABMATE_CONFIG` is a folder and `LABMATE_STORE` is a file. Use full paths. An
  empty variable counts as not set.
- While `LABMATE_CONFIG` is set, the app can't switch to another folder.
- On a Mac, an app opened from Finder also reads the environment of your login
  shell. So a variable exported in `.zshrc` counts there too.

### The settings file

The app keeps your choices in
`~/Library/Application Support/dev.labmate.app/settings.json`. You don't need to
edit it.

| Key | What it holds |
|---|---|
| `config_dir` | the config folder chosen in the app |
| `workspace` | the folder a new chat starts in |
| `model` | the model chosen in the menu |
| `turn_budget` | the thinking budget chosen in the menu; `null` is the model's own |
| `mode` | `read-only`, `workspace-write` or `full-access` |
| `theme` | `system`, `light` or `dark` |

A file that isn't valid JSON is renamed to `settings.json.bad`, and the app starts
with defaults.

## Running a model

The model menu lists every model in `models.toml`. The app never starts a model
server itself.

### An OpenAI-compatible server, local or remote

Add a table to `models.toml`:

```toml
[my-model]
provider = "openai"
base_url = "http://127.0.0.1:8000/v1"
model_id = "name-the-server-uses"     # default: the table's name
auth = { api_key_env = "MY_API_KEY" } # or { api_key = "..." }; leave it out for no key
context_window = 65536
```

- The app sends streamed requests with tools to `<base_url>/chat/completions`, so
  the server must support both.
- Every request carries a `thinking_budget_tokens` field. If your server calls it
  something else, set `thinking_field`. A server that refuses unknown fields
  won't work.
- `qwen38-27b`, the repo's default model, expects a server at
  `http://127.0.0.1:18000/v1`. The benchmark gets there through an SSH tunnel:
  see [The pod](../harness/README.md#the-pod).
- The flags the benchmark gives llama.cpp's `llama-server` are in
  [`serve.sh`](../harness/bench/pod/serve.sh).

### Claude, through the `claude` command

`claude-code-haiku` and `claude-code-opus` in the repo's `models.toml` use the
`claude_cli` provider. You need the `claude` command on your PATH, signed in.

- The app runs `claude -p` once per model call, without your `CLAUDE*` and
  `ANTHROPIC_*` variables. So it uses your Claude plan, not an API key.
- Each reply arrives whole. It doesn't stream.
- You can't set the thinking budget for these models.

### Is it answering?

Before a message goes out, the app checks the model. If nothing answers, your text
stays in the box and a banner says why, with Retry. A queued message goes without
this check.

- For a server, it asks for `<base_url>/models` and waits up to 2 seconds. Any
  reply counts, even an error. So a wrong key shows up only in the run.
- For `claude`, it looks for the command on your PATH.

Web search also needs SearXNG at `searxng_url` from `harness.toml`: see
[SearXNG on the Mac](../harness/README.md#searxng-on-the-mac).

## Permission modes

| Mode | Reading, searching, the web | Editing files | `shell` and `run_tests` |
|---|---|---|---|
| Read only | allowed | refused | refused |
| Workspace write | allowed | allowed | asks |
| Full access | allowed | allowed | allowed |

File tools stay inside the chat's folder in every mode. A shell command doesn't: it
can touch anything you can.

When a call asks, a card shows the exact command and its folder. The run's time
limit stops while it waits.

- **Reject:** the command doesn't run, and the model is told.
- **Allow once:** this call runs.
- **Always allow:** this call runs, and so do others like it in this chat, also
  after a restart. The button says what it covers:
  - **A simple shell command:** its first word. "Always allow" on `cargo test`
    covers any `cargo` command. A line with several commands is covered when the
    first word of each one is allowed.
  - **A line that can't be checked that way:** only that exact line. Examples are a
    line with `$(...)`, one that writes to a file with `>`, and one that starts
    with `sudo` or `bash`.
  - **`run_tests`:** every `run_tests` call.

Take care with "Always allow" for programs that can run other programs, such as
`python`, `make` or `find`. It lets them run anything.

## Replaying a recorded run

Replay shows recorded runs in the real view. It calls no model, and it doesn't
change your chats or settings. Use it to work on the view, or for screenshots.

In a browser, from `app/ui`:

```bash
npm run dev
```

Then open `http://localhost:1420/?replay=stream&rate=100&history=30`. Without
`replay`, every recording is listed as a saved chat.

In the app's own window:

```bash
LABMATE_REPLAY="stream&rate=100&history=30" npm run tauri dev
```

The first part is the recording's name. The rest is optional:

| Parameter | Default | What it does |
|---|---|---|
| `rate` | 60 | tokens per second for streamed text |
| `history` | 0 | how many finished turns to put above the live one |

The recordings are in `ui/src/fixtures`:

| Name | What it shows |
|---|---|
| `stream` | a live answer with a restart; a message you send in replay plays this one |
| `approval` | a run that waits for your approval |
| `blocked` | a run that reaches its time limit |
| `clean` | a run with no trouble |
| `guard` | a guard that sends the model back to work |
| `failed-tool` | a tool call that fails |
| `model_error` | a model server that can't be reached partway through |

- Both ways use port 1420, so run one at a time.
- In the app's window, the engine still opens your store at start. Set
  `LABMATE_STORE` to a temporary file to keep it out.

To make a recording from a saved run, from `app/src-tauri`:

```bash
cargo run --example record -- <events.db> --workspace-as <path> > out.json
```

It opens the file read-only and takes one session from it. `--workspace-as`
replaces the run's folder in every string. Read the result before you commit it:
the rest of the text stays as it was.

## Known limits

- A search (`grep`, `glob`, `find_symbol`) that is stopped goes on inside the app until it
  ends. Stop and quitting no longer wait for it.
- A turn running in another process (the `labmate` command) counts as unsaved until it
  ends: the store can't tell it from one that was cut off.
- `nohup` doesn't protect the app from a closing terminal: the app installs its own SIGHUP
  handler, which replaces the ignored one. Two signals within a second count as one.

## Checks

`app/check.sh` runs every check, from any folder, and stops at the first failure.
Run `npm ci` in `app/ui` first.

1. `cargo fmt --check`
2. `cargo clippy`, with warnings as errors
3. a build of the `labmate` command, which a test compares the app with
4. `cargo test`
5. the comparison of the app's requests with the command's (`LABMATE_CLI` is set, and
   a missing command fails it)
6. the generated types in `ui/src/bindings` match the commit
7. `tsc --noEmit`
8. `vitest run`
9. `vite build`

`cargo test` writes `ui/src/bindings` from the Rust types. If check 6 fails after
you changed one, commit the new files.

## Where data lives

| What | Where |
|---|---|
| Chats and their events | `~/.labmate/store/events.db`, or `LABMATE_STORE` |
| The app's settings | `~/Library/Application Support/dev.labmate.app/settings.json` |
| Harness config | the folder you chose; the app only reads it |
| Sidebar width and folded groups | the window's own web storage |

The `labmate` command uses the same store. `labmate conversations` lists the app's
chats, and `labmate chat --resume <id>` continues one. Don't continue a chat in
both at once: only one of the two turns is saved to it.

Deleting a chat in the app removes its messages and events from the store for good.

## Layout

- `src-tauri/`: the Tauri 2 shell (its own Cargo workspace). It uses the harness
  crates at `../../harness/crates/`.
- `ui/`: the React and Vite front end. Tauri loads its build from `ui/dist`.

## Rules

- Colours live only in `ui/src/styles/tokens.css`.
- Only `ui/src/api/tauri.ts` imports `@tauri-apps/*`.
- No source file is over 350 lines.
- Versions are exact. `package-lock.json` and `Cargo.lock` are committed.
