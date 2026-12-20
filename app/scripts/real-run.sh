#!/bin/bash
# Prepares the real run that the controller does by hand, and starts nothing. It makes a scratch
# workspace with a small Python bug and a failing test, a temp config copied from harness/config
# with default_model = "claude-code-haiku", a temp store, and a temp HOME for the first-launch check.
# It prints the exact `open` commands and writes the numbered steps, with what should be seen at each.
#
# The real run (Step 2) uses the owner's real HOME, so the app may write its own settings.json there.
# Preparation copies that file, with its hash, or notes that there is none, and takes a listing of
# ~/.labmate. --clean puts the copy back and checks its hash (or moves away the file the run made),
# and compares the listing. If any check fails, everything is kept and the script says where.
#
# Usage: app/scripts/real-run.sh [--app path/to/Labmate.app] [--dry-run] [--clean]
#   --dry-run  print what it would create and the commands; create nothing
#   --clean    undo the owner-data side and remove the scratch folder (only if this script made it)
set -u

HERE="$(cd "$(dirname "$0")" && pwd)"
APP_DIR="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$APP_DIR/.." && pwd)"
TMP_ROOT="${TMPDIR:-/tmp}"
DIR="${TMP_ROOT%/}/labmate-real-run"
MARK="$DIR/.labmate-real-run"
APP="$APP_DIR/src-tauri/target/release/bundle/macos/Labmate.app"
SETTINGS_DIR="$HOME/Library/Application Support/dev.labmate.app"
SETTINGS="$SETTINGS_DIR/settings.json"
LABMATE_HOME="$HOME/.labmate"
DRY=0
CLEAN=0
while [ $# -gt 0 ]; do
  case "$1" in
    --app) APP="$2"; shift ;;
    --dry-run) DRY=1 ;;
    --clean) CLEAN=1 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done
APP="${APP%/}"

# shellcheck source=lib-measure.sh
. "$HERE/lib-measure.sh"
hash_of() { shasum -a 256 "$1" | awk '{print $1}'; }

if [ "$CLEAN" = 1 ]; then
  [ -f "$MARK" ] || { echo "nothing to clean: $DIR was not made by this script" >&2; exit 1; }
  problems=0
  state="$(cat "$DIR/owner-settings.state" 2>/dev/null)"
  if [ "$state" = present ]; then
    want="$(cat "$DIR/owner-settings.sha256")"
    if [ -e "$SETTINGS" ] && [ "$(hash_of "$SETTINGS")" != "$want" ]; then
      mv "$SETTINGS" "$DIR/app-written-settings.json"
      echo "the run changed settings.json; its version is moved into $DIR, removed with it"
    fi
    if [ ! -e "$SETTINGS" ]; then
      cp -p "$DIR/owner-settings.json" "$SETTINGS"
    fi
    if [ "$(hash_of "$SETTINGS")" = "$want" ]; then
      echo "settings.json put back; hash matches"
    else
      echo "settings.json hash does NOT match the copy taken at preparation" >&2
      problems=1
    fi
  elif [ "$state" = absent ]; then
    if [ -e "$SETTINGS" ]; then
      mv "$SETTINGS" "$DIR/app-written-settings.json"
      echo "there was no settings.json before the run; the one the run made is moved into $DIR, removed with it"
    fi
    if [ -e "$SETTINGS" ]; then
      echo "settings.json still exists after the move" >&2
      problems=1
    else
      echo "no settings.json, as before the run"
    fi
  else
    echo "no record of the settings state in $DIR; not touching settings.json" >&2
    problems=1
  fi
  listing "$LABMATE_HOME" > "$DIR/owner-labmate-after.txt"
  if cmp -s "$DIR/owner-labmate-before.txt" "$DIR/owner-labmate-after.txt"; then
    echo "~/.labmate: listing unchanged"
  else
    echo "~/.labmate: listing CHANGED (diff below)" >&2
    diff "$DIR/owner-labmate-before.txt" "$DIR/owner-labmate-after.txt" >&2
    problems=1
  fi
  if [ "$problems" = 0 ]; then
    rm -rf "$DIR"
    echo "removed $DIR"
    exit 0
  fi
  echo "a check failed: everything is kept in $DIR (copy of settings: $DIR/owner-settings.json)" >&2
  exit 1
fi

CONFIG_SRC="$REPO/harness/config"
[ -d "$CONFIG_SRC" ] || { echo "missing harness config at $CONFIG_SRC" >&2; exit 1; }

if [ "$DRY" = 1 ]; then
  echo "DRY RUN: nothing is created. Would make $DIR with:"
  echo "  workspace/  stats.py (mean() of an empty list fails) and test_stats.py (expects ValueError)"
  echo "  config/     a copy of $CONFIG_SRC with default_model = \"claude-code-haiku\""
  echo "  store/      the temp event store for the real run"
  echo "  home/       an empty HOME for the first-launch check"
  echo "  owner-settings.*  a copy of $SETTINGS with its hash, or a note that there is none"
  echo "  owner-labmate-before.txt  a listing of $LABMATE_HOME"
  echo "  STEPS.md    the numbered steps"
  echo "App: $APP"
  exit 0
fi

[ -x "$APP/Contents/MacOS/labmate-app" ] || {
  echo "no built app at $APP; build it first: npm run tauri build -- --bundles app (or pass --app)" >&2
  exit 1
}
if [ -e "$DIR" ] && [ ! -f "$MARK" ]; then
  echo "$DIR exists and was not made by this script; move it or choose another TMPDIR" >&2
  exit 1
fi

rm -rf "$DIR"
mkdir -p "$DIR/workspace" "$DIR/store" "$DIR/home"
: > "$MARK"

# The owner's own state, taken before the real run: settings.json (copied, not moved) and ~/.labmate.
listing "$LABMATE_HOME" > "$DIR/owner-labmate-before.txt"
if [ -e "$SETTINGS" ]; then
  cp -p "$SETTINGS" "$DIR/owner-settings.json"
  hash_of "$SETTINGS" > "$DIR/owner-settings.sha256"
  echo present > "$DIR/owner-settings.state"
  echo "settings.json copied with its hash ($(cat "$DIR/owner-settings.sha256"))"
else
  echo absent > "$DIR/owner-settings.state"
  echo "no settings.json at $SETTINGS; the run's own file, if any, is removed in --clean"
fi

cat > "$DIR/workspace/stats.py" <<'PY'
def mean(values):
    return sum(values) / len(values)
PY
cat > "$DIR/workspace/test_stats.py" <<'PY'
import pytest

from stats import mean


def test_mean_of_numbers():
    assert mean([1, 2, 3]) == 2


def test_mean_of_empty_list_says_why():
    with pytest.raises(ValueError):
        mean([])
PY

cp -R "$CONFIG_SRC" "$DIR/config"
sed -E -i '' 's/^default_model = .*/default_model = "claude-code-haiku"/' "$DIR/config/harness.toml"
grep -q '^default_model = "claude-code-haiku"' "$DIR/config/harness.toml" || {
  echo "could not set default_model in the temp config" >&2
  exit 1
}

GOAL='Fix the empty-list case in stats.py so mean() raises a ValueError with a clear message, then run the tests in test_stats.py and report whether they pass.'
GOAL2='Read every file in the workspace and summarise each one at length, in detail.'

# The steps: the words are fixed, the folders and the goals are filled in here.
cat > "$DIR/STEPS.md" <<STEPS_END
# The real run (scratch folder: $DIR)

Everything below uses temp folders, except Step 2, which uses your real HOME so the app's own
settings.json lives in the usual place. ~/.labmate is not touched by the run. Close other apps
first, and check the load with \`uptime\`.

Step 0. Check the model's CLI and the shell.
  - In Terminal: \`command -v claude\` should print a path (the headless CLI for claude-code-haiku).
  - Expected: a path. If nothing, stop and report it.

Step 1. First launch, with an empty HOME (the setup screen).
  - Run:
    open -n --env HOME="$DIR/home" --env LABMATE_STORE="$DIR/home-store.db" "$APP"
    (LABMATE_CONFIG is not set on purpose: the setup screen must appear.)
  - Expected: the setup screen asks for the config folder. Choose "$DIR/config".
    The model list then shows claude-code-haiku.
  - Quit with ⌘Q. Expected: a settings.json under "$DIR/home/Library/Application Support/dev.labmate.app/".

Step 2. The real run (your real HOME: choosing a folder or a theme writes the app's settings.json).
  - Run:
    open -n --env LABMATE_CONFIG="$DIR/config" --env LABMATE_STORE="$DIR/store/events.db" "$APP"
  - Expected: the window opens on a new chat, not a replay. Choose the folder "$DIR/workspace".

Step 3. Goal one (a fix with a test).
  - Type: $GOAL
  - Expected: the steps show reads, an edit to stats.py and a test run. The answer appears
    (claude-code-haiku does not stream text, so the answer may appear all at once).
    The end line says "Done in ..." with the tool calls. Then, in Terminal:
    cd "$DIR/workspace" && python3 -m pytest -q    Expected: 2 passed.
  - If an approval card appears: approve once. Expected: the card goes and the step continues.

Step 4. Goal two, then stop.
  - Type: $GOAL2
  - Press Esc twice quickly while it runs.
  - Expected: the end line says "Stopped". Reopen the chat from the sidebar: the same turn shows.

Step 5. Quit with a run live.
  - Type the goal again. While it runs, press ⌘Q.
  - Expected: the app asks; choose to stop and quit. The app quits. Start it again with Step 2's
    command: the chat list shows the chat, and its last turn is readable.

Step 6. Copy, paste, undo, select all.
  - In the message box type a line, press ⌘A, ⌘C, then ⌘V twice, then ⌘Z.
  - Then the same from the Edit menu. Expected: each does what it says, from the menu and from the keys.

Step 7. The app's light and dark choice, against the Mac's.
  - With the Mac on Dark, choose Light in the app. Expected: the sidebar looks light too. Its
    see-through background follows the app's choice, not the Mac's.
  - Then with the Mac on Light, choose Dark in the app. Expected: the sidebar looks dark too.
  - Set the Mac back to what it was. Describe what you see each time.

Step 8. Links.
  - In a chat, a web link opens in the default browser, and the window stays on the app.
  - Expected: navigation to anything but the app's own page is refused in the window.

Step 9. Quit with the page focused.
  - Click the chat, press ⌘Q. Expected: the app quits with no prompt, since no run is live.

Afterwards: remove the scratch folder with
    $HERE/real-run.sh --clean
It puts your settings.json back (checked by hash) and checks ~/.labmate, and prints both results.
STEPS_END

echo "Prepared $DIR"
echo "  workspace: $DIR/workspace"
echo "  config:    $DIR/config (default_model = claude-code-haiku)"
echo "  steps:     $DIR/STEPS.md"
echo
echo "The commands (run them yourself, in the order STEPS.md gives):"
echo "  open -n --env HOME=\"$DIR/home\" --env LABMATE_STORE=\"$DIR/home-store.db\" \"$APP\""
echo "  open -n --env LABMATE_CONFIG=\"$DIR/config\" --env LABMATE_STORE=\"$DIR/store/events.db\" \"$APP\""
echo "Nothing has been started."
