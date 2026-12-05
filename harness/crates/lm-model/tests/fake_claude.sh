#!/bin/sh
# Stand-in for `claude -p`. Records argv and stdin, then behaves per $FAKE_MODE.
# FAKE_DIR holds argv, stdin, count, and reply.json (the canned stdout for mode ok).
printf '%s\n' "$@" > "$FAKE_DIR/argv"
cat > "$FAKE_DIR/stdin"
echo x >> "$FAKE_DIR/count"
env > "$FAKE_DIR/env"
case "$FAKE_MODE" in
  fail) echo "boom from fake claude" >&2; exit 1 ;;
  sleep) exec sleep 30 ;;
  *) cat "$FAKE_DIR/reply.json" ;;
esac
