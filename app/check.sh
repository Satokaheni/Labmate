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
(cd "$APP/src-tauri" && cargo clippy --all-targets -- -D warnings)

step "cargo test"
(cd "$APP/src-tauri" && cargo test)

step "bindings are unchanged (git diff on ui/src/bindings)"
git -C "$APP" diff --exit-code -- ui/src/bindings

step "tsc --noEmit"
(cd "$APP/ui" && npm run --silent typecheck)

step "vitest run"
(cd "$APP/ui" && npm run --silent test)

step "vite build"
(cd "$APP/ui" && npm run --silent build)

echo
echo "All checks passed."
