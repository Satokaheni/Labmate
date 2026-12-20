#!/usr/bin/env bash
# Runs every check for the app, from any folder. Stops at the first failure.
set -euo pipefail

APP="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

step() {
  echo
  echo "==> $1"
}

step "cargo fmt --check"
(cd "$APP/src-tauri" && cargo fmt --check)

step "cargo clippy -D warnings"
(cd "$APP/src-tauri" && cargo clippy --locked --all-targets -- -D warnings)

step "build the labmate command line (the comparison below runs it)"
(cd "$APP/../harness" && cargo build --locked -p lm-cli)
LABMATE_CLI="${CARGO_TARGET_DIR:-$APP/../harness/target}/debug/labmate"

step "cargo test"
(cd "$APP/src-tauri" && cargo test --locked)

step "the app and the labmate command line send the same requests"
# These tests are #[ignore]d so a missing binary can't pass them by skipping; with LABMATE_CLI
# set, a missing binary fails them.
(cd "$APP/src-tauri" && LABMATE_CLI="$LABMATE_CLI" cargo test --locked --test same_as_cli -- --ignored)

step "bindings are unchanged (no tracked change or untracked file under ui/src/bindings)"
changed="$(git -C "$APP" status --porcelain --untracked-files=all -- ui/src/bindings)"
if [ -n "$changed" ]; then
  echo "bindings differ from the commit:"
  echo "$changed"
  exit 1
fi

step "tsc --noEmit"
(cd "$APP/ui" && npm run --silent typecheck)

step "vitest run"
(cd "$APP/ui" && npm run --silent test)

step "vite build"
(cd "$APP/ui" && npm run --silent build)

echo
echo "All checks passed."
