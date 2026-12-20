# Shared helpers for measure.sh and its test. Sourced, not run.
#
# A process is signalled only if it is the bundle's binary now: a pid can be reused on a busy Mac,
# so each signal first reads the command line of that pid.

# Whether pid $1 is running the binary $2 right now.
pid_is_bundle() {
  local pid="$1" bin="$2" cmd
  [ -n "$pid" ] || return 1
  cmd="$(ps -o command= -p "$pid" 2>/dev/null)" || return 1
  [ -n "$cmd" ] || return 1
  case "$cmd" in
    "$bin" | "$bin "*) return 0 ;;
    *) return 1 ;;
  esac
}

# Sends signal $1 to pid $2 only if pid $2 is the binary $3. Returns 1 and sends nothing otherwise.
signal_bundle_pid() {
  pid_is_bundle "$2" "$3" || return 1
  kill -"$1" "$2" 2>/dev/null
}

# STARTED is the array of pids this script launched and has not seen end. Removes pid $1 from it.
started_forget() {
  local keep=() p
  for p in "${STARTED[@]:-}"; do
    [ -n "$p" ] && [ "$p" != "$1" ] && keep+=("$p")
  done
  STARTED=("${keep[@]:-}")
}

# Quits every pid still in STARTED that is still the binary $1. Pids not in STARTED are never touched.
started_terminate() {
  local bin="$1" p
  for p in "${STARTED[@]:-}"; do
    [ -n "$p" ] && signal_bundle_pid TERM "$p" "$bin"
  done
}

# A listing of the files in a folder (not the folders: adding and removing a file changes a folder's
# mtime even when nothing is left behind), with name, size and mtime, sorted.
listing() {
  if [ -e "$1" ]; then
    find "$1" -type f -exec stat -f '%N|%z|%m' {} + 2>/dev/null | sort
  else
    echo "absent: $1"
  fi
}

# The median of the numbers on standard input, one per line; "n/a" when there are none.
median() {
  sort -n | awk '{ a[NR] = $1 } END {
    if (NR == 0) { print "n/a"; exit }
    if (NR % 2) print a[(NR + 1) / 2]; else print (a[NR / 2] + a[NR / 2 + 1]) / 2
  }'
}
