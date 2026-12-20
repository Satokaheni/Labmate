#!/bin/bash
# Tests that the scripts touch only what they started and what they made. Needs no app: the
# signalling rules run against stand-in processes, and real-run.sh runs against a temp HOME and a
# temp TMPDIR with a placeholder bundle that is never launched.
#
# Usage: app/scripts/test-touch-only.sh
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=lib-measure.sh
. "$HERE/lib-measure.sh"

T="$(mktemp -d "${TMPDIR:-/tmp}/labmate-touch-test.XXXXXX")"
PIDS=()
cleanup() {
  local p
  for p in "${PIDS[@]:-}"; do [ -n "$p" ] && kill "$p" 2>/dev/null; done
  rm -rf "$T"
}
trap cleanup EXIT

PASS=0
FAIL=0
expect() { # expect <description> <command...>: the command must succeed
  local desc="$1"; shift
  if "$@"; then PASS=$((PASS + 1)); echo "ok   $desc"; else FAIL=$((FAIL + 1)); echo "FAIL $desc"; fi
}
refuse() { # refuse <description> <command...>: the command must fail
  local desc="$1"; shift
  if "$@"; then FAIL=$((FAIL + 1)); echo "FAIL $desc"; else PASS=$((PASS + 1)); echo "ok   $desc"; fi
}
alive() { kill -0 "$1" 2>/dev/null; }

BIN="$T/fake/Labmate.app/Contents/MacOS/labmate-app"
mkdir -p "$(dirname "$BIN")"

# A stand-in for the app: a process whose command line is the bundle's binary.
# Each sets LAST to the new pid. Not called in $(...): the pid must reach PIDS for the cleanup.
standin() {
  bash -c 'exec -a "$0" sleep 300' "$BIN" &
  LAST=$!
  PIDS+=("$LAST")
}
# A process that is not the app at all.
unrelated() {
  sleep 300 &
  LAST=$!
  PIDS+=("$LAST")
}

echo "== signalling rules =="
standin; A=$LAST
unrelated; U=$LAST
sleep 0.3
expect "the stand-in is the bundle's binary" pid_is_bundle "$A" "$BIN"
refuse "an unrelated process is not the bundle's binary" pid_is_bundle "$U" "$BIN"
refuse "signalling an unrelated process sends nothing" signal_bundle_pid TERM "$U" "$BIN"
expect "the unrelated process is still alive after that" alive "$U"
expect "signalling the stand-in quits it" signal_bundle_pid TERM "$A" "$BIN"
sleep 0.5
refuse "the stand-in is gone after TERM" alive "$A"
refuse "a dead pid is never the bundle's binary" pid_is_bundle "$A" "$BIN"

echo "== the list of started pids =="
standin; S=$LAST
unrelated; U2=$LAST
sleep 0.3
STARTED=("$U2" "$S")
started_forget "$S"
expect "a run's pid leaves the list when the run ends" test "${#STARTED[@]}" -eq 1
expect "the pid that is left is the other one" test "${STARTED[0]}" = "$U2"
started_forget "$U2"
expect "forgetting the last pid leaves an empty list" test -z "${STARTED[0]:-}"

# A pid that was started and ended, then reused by something else: it must not be signalled.
unrelated; REUSED=$LAST
sleep 0.3
STARTED=("$REUSED")
started_terminate "$BIN"
expect "a listed pid that is not the bundle's binary is not signalled" alive "$REUSED"
STARTED=()
standin; S2=$LAST
sleep 0.3
started_terminate "$BIN"
sleep 0.5
expect "a stand-in no longer listed is not signalled at the end" alive "$S2"
STARTED=("$S2")
started_terminate "$BIN"
sleep 0.5
refuse "a listed stand-in is quit at the end" alive "$S2"

echo "== medians =="
expect "median of 3 1 2 is 2" test "$(printf '3\n1\n2\n' | median)" = 2
expect "median of 4 values is their middle pair" test "$(printf '1\n2\n3\n4\n' | median)" = 2.5
expect "median of nothing is n/a" test "$(printf '' | median)" = "n/a"

echo "== real-run.sh with a temp HOME =="
FAKE_HOME="$T/home"
TMP_RUN="$T/tmp"
mkdir -p "$FAKE_HOME/.labmate/config" "$TMP_RUN"
echo "owner config" > "$FAKE_HOME/.labmate/config/a.txt"
SETTINGS_DIR="$FAKE_HOME/Library/Application Support/dev.labmate.app"
SETTINGS="$SETTINGS_DIR/settings.json"
mkdir -p "$SETTINGS_DIR"
echo '{"theme":"dark"}' > "$SETTINGS"
ORIGINAL="$T/original-settings.json"
cp "$SETTINGS" "$ORIGINAL"
PLACEHOLDER="$T/placeholder/Labmate.app"
mkdir -p "$PLACEHOLDER/Contents/MacOS"
printf '#!/bin/bash\nexit 0\n' > "$PLACEHOLDER/Contents/MacOS/labmate-app"
chmod +x "$PLACEHOLDER/Contents/MacOS/labmate-app"
RUN_DIR="$TMP_RUN/labmate-real-run"
APP_SCRIPTS="$HERE"
rn() { HOME="$FAKE_HOME" TMPDIR="$TMP_RUN" bash "$APP_SCRIPTS/real-run.sh" "$@"; }

expect "preparation succeeds with a temp HOME" rn --app "$PLACEHOLDER" > "$T/prep.log" 2>&1
expect "the owner's settings.json is copied, with its hash" test -f "$RUN_DIR/owner-settings.json"
expect "the copy matches the file at preparation" cmp -s "$ORIGINAL" "$RUN_DIR/owner-settings.json"
expect "the ~/.labmate listing is taken before the run" test -s "$RUN_DIR/owner-labmate-before.txt"

echo '{"theme":"light"}' > "$SETTINGS"
expect "clean succeeds when the run changed settings.json" rn --clean > "$T/clean.log" 2>&1
expect "settings.json is put back exactly as it was" cmp -s "$ORIGINAL" "$SETTINGS"
refuse "a successful clean removes the scratch folder" test -e "$RUN_DIR"

echo "== no settings.json before the run =="
rm -f "$SETTINGS"
expect "preparation succeeds with no settings.json" rn --app "$PLACEHOLDER" > "$T/prep2.log" 2>&1
expect "preparation records that there was none" test "$(cat "$RUN_DIR/owner-settings.state")" = absent
echo '{"theme":"system"}' > "$SETTINGS"
expect "clean succeeds when the run made settings.json" rn --clean > "$T/clean2.log" 2>&1
refuse "the file the run made is removed again" test -e "$SETTINGS"

echo "== a failed check keeps everything =="
rm -f "$SETTINGS"
expect "preparation succeeds again" rn --app "$PLACEHOLDER" > "$T/prep3.log" 2>&1
echo "stray" > "$FAKE_HOME/.labmate/config/new-file.txt"
refuse "clean refuses to call it done when ~/.labmate changed" rn --clean > "$T/clean3.log" 2>&1
expect "the scratch folder is kept after a failed check" test -f "$RUN_DIR/owner-labmate-before.txt"
expect "the kept folder says where it is" grep -q "$RUN_DIR" "$T/clean3.log"
rm -f "$FAKE_HOME/.labmate/config/new-file.txt"
rn --clean > /dev/null 2>&1
refuse "after the stray file is gone, clean finishes" test -e "$RUN_DIR"

echo
echo "$PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
