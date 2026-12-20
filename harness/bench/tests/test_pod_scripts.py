"""Dry-run and parser tests for the pod scripts in bench/pod/.

Nothing here rents a pod or contacts RunPod. Every runpodctl call goes to a
fake script placed first on PATH. The fake keeps its own pod list, so a create
that silently makes a pod shows up in the next listing. The hard-stop timer and
the process killer are replaced by recorder scripts, so no test starts a real
timer or kills a real process.
"""

import importlib.util
import json
import os
import re
import shutil
import subprocess
import time
from pathlib import Path

import pytest

BENCH = Path(__file__).resolve().parents[1]
POD = BENCH / "pod"
GPU_ORDER = [
    "NVIDIA L40",
    "NVIDIA RTX A6000",
    "NVIDIA L40S",
    "NVIDIA RTX 6000 Ada Generation",
]

FAKE_RUNPODCTL = r"""#!/usr/bin/env bash
echo "$*" >> "$FAKE_LOG"
PODS="$FAKE_DIR/pods"
touch "$PODS"
gpu=""
prev=""
for a in "$@"; do
  if [ "$prev" = "--gpu-id" ]; then gpu="$a"; fi
  prev="$a"
done
case "$1 $2" in
  "get pod")
    mode=$(cat "$FAKE_DIR/list_mode" 2>/dev/null || echo ok)
    okn=$(cat "$FAKE_DIR/list_ok" 2>/dev/null || echo 0)
    seen=$(cat "$FAKE_DIR/list_seen" 2>/dev/null || echo 0)
    echo $((seen + 1)) > "$FAKE_DIR/list_seen"
    if [ -e "$FAKE_DIR/get_unauthorized" ]; then
      msg=$(cat "$FAKE_DIR/get_unauthorized")
      echo "${msg:-Error: Unauthorized}"
      exit 0
    fi
    echo "warning: 'runpodctl get pod' is deprecated, use 'runpodctl pod list' instead" >&2
    if [ "$seen" -ge "$okn" ]; then
      case "$mode" in
        fail)
          echo "Error: request failed" >&2
          exit 1
          ;;
        empty)
          exit 0
          ;;
        headerless)
          echo "Error: unauthorized"
          exit 0
          ;;
        hang)
          trap '' ALRM  # like a Go binary: SIGALRM is ignored
          exec sleep 30
          ;;
      esac
    fi
    printf 'ID\tNAME\tGPU\tIMAGE NAME\tSTATUS\n'
    while read -r id name; do
      [ -n "$id" ] || continue
      if [ -z "$3" ] || [ "$3" = "$id" ]; then echo "$id $name RUNNING"; fi
    done < "$PODS"
    # A good headed listing with the pod's row, followed by a complaint: only the grep clause
    # of the probe can refuse these.
    if [ "$seen" -ge "$okn" ]; then
      case "$mode" in
        listed_unauthorized) echo "request was unauthorized for 2 other pods" ;;
        listed_error) echo "Error: could not fetch cost data" ;;
      esac
    fi
    exit 0
    ;;
  "remove pod"|"pod delete")
    if [ "$1" = remove ]; then counter=remove_fails; else counter=delete_fails; fi
    if [ "$1" = remove ] && [ "$(cat "$FAKE_DIR/remove_mode" 2>/dev/null)" = hang ]; then
      trap '' ALRM  # like a Go binary: SIGALRM is ignored
      exec sleep 30
    fi
    left=$(cat "$FAKE_DIR/$counter" 2>/dev/null || echo 0)
    if [ "$left" -gt 0 ]; then
      echo $((left - 1)) > "$FAKE_DIR/$counter"
      echo "remove failed (transient)" >&2
      exit 1
    fi
    grep -v "^$3 " "$PODS" > "$PODS.tmp" || true
    mv "$PODS.tmp" "$PODS"
    echo "removed $3"
    exit 0
    ;;
  "pod create") ;;
  *)
    echo "fake runpodctl: unexpected $*" >&2
    exit 2
    ;;
esac
case "${FAKE_MODE:-stock}" in
  stock)
    if [ "$gpu" = "NVIDIA L40" ]; then
      echo '{"error": "no instances available"}'
      echo "Usage: runpodctl pod create [flags]"
      exit 1
    fi
    ;;
  none)
    echo '{"error": "no instances available"}'
    echo "Usage: runpodctl pod create [flags]"
    exit 1
    ;;
  unparsed)
    echo '{"id": "pod9", "costPerHr": 0.5'
    exit 0
    ;;
  silent)
    echo "pod123xyz labmate-bench" >> "$PODS"
    exit 0
    ;;
  hang)
    trap '' ALRM  # like a Go binary: SIGALRM is ignored
    exec sleep 30
    ;;
esac
echo "pod123xyz labmate-bench" >> "$PODS"
cat <<'JSON'
{
  "id": "pod123xyz",
  "costPerHr": 0.69,
  "memoryInGb": 62
}
JSON
"""

# Stays alive like a real timer would, so create_pod.sh's "is it running?" check passes.
# The fixture kills the pids it records.
RECORDER_ARMED = """#!/usr/bin/env bash
echo "$*" >> "$FAKE_DIR/armed"
echo $$ >> "$FAKE_DIR/armed.pids"
exec sleep 120
"""

RECORDER_DEAD = """#!/usr/bin/env bash
echo "$*" >> "$FAKE_DIR/armed"
exit 1
"""

# Never the real osascript: a failed hard stop must not pop a real notification in tests.
RECORDER_OSASCRIPT = """#!/usr/bin/env bash
echo "$*" >> "$FAKE_DIR/osascript.log"
"""

RECORDER_PKILL = """#!/usr/bin/env bash
echo "$*" >> "$FAKE_DIR/pkill.log"
"""


class Fake:
    def __init__(self, env, fake_dir, state):
        self.env = env
        self.dir = fake_dir
        self.state = state

    def calls(self):
        path = self.dir / "calls.log"
        return path.read_text().splitlines() if path.exists() else []

    def creates(self):
        return [c for c in self.calls() if c.startswith("pod create")]

    def set_pods(self, text):
        (self.dir / "pods").write_text(text)

    def pods(self):
        return (self.dir / "pods").read_text()

    def set_remove_fails(self, n):
        (self.dir / "remove_fails").write_text(str(n))

    def set_delete_fails(self, n):
        (self.dir / "delete_fails").write_text(str(n))

    def set_list_mode(self, mode, ok=0):
        (self.dir / "list_mode").write_text(mode)
        (self.dir / "list_ok").write_text(str(ok))

    def set_remove_mode(self, mode):
        (self.dir / "remove_mode").write_text(mode)

    def armed(self):
        path = self.dir / "armed"
        return path.read_text().splitlines() if path.exists() else []

    def notifications(self):
        path = self.dir / "osascript.log"
        return path.read_text().splitlines() if path.exists() else []

    def pkill_calls(self):
        path = self.dir / "pkill.log"
        return path.read_text().splitlines() if path.exists() else []


@pytest.fixture
def fake(tmp_path):
    bindir = tmp_path / "bin"
    bindir.mkdir()
    exe = bindir / "runpodctl"
    exe.write_text(FAKE_RUNPODCTL)
    exe.chmod(0o755)

    fake_dir = tmp_path / "fake"
    fake_dir.mkdir()
    (fake_dir / "pods").write_text("")
    arm = bindir / "record-arm"
    arm.write_text(RECORDER_ARMED)
    arm.chmod(0o755)
    pk = bindir / "record-pkill"
    pk.write_text(RECORDER_PKILL)
    pk.chmod(0o755)

    osa = bindir / "osascript"
    osa.write_text(RECORDER_OSASCRIPT)
    osa.chmod(0o755)

    env = {
        "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}",
        # Keep retry waits tiny so the never-gone cases finish in a couple of seconds.
        "HARD_STOP_BACKOFFS": "0 0 0",
        "HARD_STOP_REPEAT_S": "0",
        "HARD_STOP_CAP_S": "4",
        "HARD_STOP_ARM_WAIT": "0.3",
        "RUNPODCTL_CALL_TIMEOUT": "2",
        "FAKE_DIR": str(fake_dir),
        "FAKE_LOG": str(fake_dir / "calls.log"),
        "HARD_STOP_BIN": str(arm),
        "HARD_STOP_PKILL": str(pk),
        "BENCH_POD_STATE": str(tmp_path / "state"),
    }
    yield Fake(env, fake_dir, tmp_path / "state")
    pids = fake_dir / "armed.pids"
    if pids.exists():
        for pid in pids.read_text().split():
            try:
                os.kill(int(pid), 15)
            except (ProcessLookupError, ValueError):
                pass


def run(args, env=None, timeout=60):
    merged = dict(os.environ)
    for key, value in (env or {}).items():
        if value is None:
            merged.pop(key, None)
        else:
            merged[key] = value
    return subprocess.run(
        ["bash", *map(str, args)],
        capture_output=True,
        text=True,
        env=merged,
        timeout=timeout,
    )


def run_py(args, stdin=""):
    return subprocess.run(
        ["python3", *map(str, args)],
        input=stdin,
        capture_output=True,
        text=True,
        timeout=30,
    )


def load_parser():
    spec = importlib.util.spec_from_file_location("parse_create", POD / "parse_create.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def wait_for(path, timeout=5.0):
    end = time.time() + timeout
    while time.time() < end:
        if path.exists():
            return True
        time.sleep(0.05)
    return path.exists()


# --- bash -n on every script -------------------------------------------------


@pytest.mark.parametrize(
    "script",
    ["create_pod.sh", "setup.sh", "serve.sh", "tunnel.sh", "hard_stop.sh"],
)
def test_script_passes_bash_syntax_check(script):
    result = run(["-n", POD / script])
    assert result.returncode == 0, result.stderr


# --- parser -------------------------------------------------------------------

PRETTY_SUCCESS = """{
  "id": "pod123xyz",
  "costPerHr": 0.69,
  "machine": {
    "gpuDisplayName": "NVIDIA L40"
  }
}
"""

ERROR_THEN_USAGE = """{"error": "no instances available"}
Usage: runpodctl pod create [flags] {name}
  --gpu-id string   GPU type
"""


def test_parser_reads_pretty_printed_success_reply():
    parser = load_parser()
    pod = parser.find_pod(PRETTY_SUCCESS)
    assert pod["id"] == "pod123xyz"
    assert pod["costPerHr"] == 0.69


def test_parser_ignores_error_reply_followed_by_usage_text():
    parser = load_parser()
    assert parser.find_pod(ERROR_THEN_USAGE) is None


def test_parser_finds_success_after_leading_noise():
    parser = load_parser()
    assert parser.find_pod("warning: slow {not json\n" + PRETTY_SUCCESS)["id"] == "pod123xyz"


def test_parser_cli_prints_id_and_price_and_exits_nonzero_without_id():
    ok = run_py([POD / "parse_create.py"], stdin=PRETTY_SUCCESS)
    assert ok.returncode == 0
    assert ok.stdout.strip() == "pod123xyz\t0.69"
    bad = run_py([POD / "parse_create.py"], stdin=ERROR_THEN_USAGE)
    assert bad.returncode == 1
    assert bad.stdout == ""


# --- serve.sh -----------------------------------------------------------------

SERVER_FLAGS = [
    ("--parallel", "2"),
    ("--ctx-size", "131072"),
    ("--cache-type-k", "q8_0"),
    ("--cache-type-v", "q8_0"),
    ("-fa", "on"),
    ("--swa-full", None),
    ("--jinja", None),
    ("--api-key", "not-needed"),
    ("-ngl", "999"),
]


def serve_print_cmd(*extra):
    result = run([POD / "serve.sh", "--print-cmd", "x.gguf", *extra])
    assert result.returncode == 0, result.stderr
    return result.stdout.split()


@pytest.mark.parametrize("flag,value", SERVER_FLAGS)
def test_serve_print_cmd_has_each_global_flag_exactly_once(flag, value):
    words = serve_print_cmd()
    assert words.count(flag) == 1, words
    if value is not None:
        assert words[words.index(flag) + 1] == value


def test_serve_print_cmd_uses_pinned_llama_build_and_gguf_path():
    text = " ".join(serve_print_cmd())
    assert "llama-b12942" in text
    assert "/root/work/gguf/x.gguf" in text
    assert "--host 127.0.0.1" in text and "--port 8000" in text


def test_serve_print_cmd_passes_sampler_args_through():
    words = serve_print_cmd("--temp", "1.0", "--top-p", "0.95")
    assert words[words.index("--temp") + 1] == "1.0"
    assert words[words.index("--top-p") + 1] == "0.95"


# --- create_pod.sh -------------------------------------------------------------


def test_create_dry_run_lists_four_gpus_in_order_and_calls_nothing(fake):
    result = run([POD / "create_pod.sh", "--dry-run", "2"], env=fake.env)
    assert result.returncode == 0, result.stderr
    positions = [result.stdout.index(f'"{gpu}"') for gpu in GPU_ORDER]
    assert positions == sorted(positions)
    assert len(re.findall(r"runpodctl pod create", result.stdout)) == 4
    assert "--container-disk-in-gb 120" in result.stdout
    assert "runpod/pytorch:1.0.2-cu1281-torch280-ubuntu2404" in result.stdout
    assert fake.calls() == []
    assert fake.armed() == []
    assert not (fake.state / "pod.id").exists()


def test_create_tries_only_the_gpus_named_in_the_environment(fake):
    env = dict(fake.env, BENCH_POD_GPUS="NVIDIA A40,NVIDIA RTX A6000")
    result = run([POD / "create_pod.sh", "--dry-run", "3"], env=env)
    assert result.returncode == 0, result.stderr
    assert re.findall(r'--gpu-id "([^"]+)"', result.stdout) == ["NVIDIA A40", "NVIDIA RTX A6000"]
    assert fake.calls() == []


def test_create_rejects_missing_hours(fake):
    result = run([POD / "create_pod.sh"], env=fake.env)
    assert result.returncode != 0
    assert fake.calls() == []


def test_create_retries_next_gpu_after_error_reply_and_records_pod(fake):
    result = run([POD / "create_pod.sh", "2"], env=dict(fake.env, FAKE_MODE="stock"))
    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "POD pod123xyz PRICE 0.69 PROJECTED 1.38"
    assert (fake.state / "pod.id").read_text().strip() == "pod123xyz"
    creates = fake.creates()
    assert len(creates) == 2
    assert f"--gpu-id {GPU_ORDER[0]}" in creates[0]
    assert f"--gpu-id {GPU_ORDER[1]}" in creates[1]


def test_create_reports_no_gpu_after_trying_each_once(fake):
    result = run([POD / "create_pod.sh", "2"], env=dict(fake.env, FAKE_MODE="none"))
    assert result.returncode == 2
    assert "no GPU available" in result.stderr
    creates = fake.creates()
    assert len(creates) == 4
    for gpu, call in zip(GPU_ORDER, creates, strict=True):
        assert f"--gpu-id {gpu}" in call
    assert not (fake.state / "pod.id").exists()


def test_create_stops_when_reply_has_an_id_but_does_not_parse(fake):
    result = run([POD / "create_pod.sh", "2"], env=dict(fake.env, FAKE_MODE="unparsed"))
    assert result.returncode == 3
    assert len(fake.creates()) == 1
    assert not (fake.state / "pod.id").exists()


def test_silent_create_that_made_a_pod_is_adopted_not_recreated(fake):
    # The create prints nothing, but the pod exists. The script must list pods,
    # adopt the one it finds, and never issue a second create.
    result = run([POD / "create_pod.sh", "2"], env=dict(fake.env, FAKE_MODE="silent"))
    assert result.returncode == 0, result.stderr
    assert len(fake.creates()) == 1
    assert (fake.state / "pod.id").read_text().strip() == "pod123xyz"
    assert result.stdout.strip() == "POD pod123xyz PRICE - PROJECTED -"
    assert wait_for(fake.dir / "armed")
    assert fake.armed() == ["pod123xyz 120"]


def test_hung_create_is_bounded_and_not_retried_when_no_pod_appears(fake):
    env = dict(fake.env, FAKE_MODE="hang", BENCH_CREATE_TIMEOUT="1")
    result = run([POD / "create_pod.sh", "2"], env=env, timeout=30)
    assert result.returncode == 3, result.stderr
    assert len(fake.creates()) == 1
    assert not (fake.state / "pod.id").exists()


PERL_SHIM = """#!/bin/sh
# Records the time limit of any `pod create` watchdog call, then fails it; other calls pass through.
case "$*" in
  *"pod create"*)
    prev=""
    for a in "$@"; do
      if [ "$a" = runpodctl ]; then echo "$prev" >> "$FAKE_DIR/create_limit"; fi
      prev="$a"
    done
    exit 1
    ;;
esac
exec /usr/bin/perl "$@"
"""


@pytest.mark.parametrize(
    ("value", "expected"), [("0", "120"), ("-5", "120"), ("soon", "120"), ("7", "7")]
)
def test_create_validates_the_create_timeout_value(fake, value, expected):
    shim = Path(fake.env["PATH"].split(os.pathsep)[0]) / "perl"
    shim.write_text(PERL_SHIM)
    shim.chmod(0o755)
    env = dict(fake.env, BENCH_CREATE_TIMEOUT=value)
    run([POD / "create_pod.sh", "2"], env=env, timeout=30)
    limits = (fake.dir / "create_limit").read_text().split()
    assert limits and set(limits) == {expected}, limits


def test_existing_pod_id_file_refuses_before_any_create(fake):
    fake.state.mkdir(parents=True, exist_ok=True)
    (fake.state / "pod.id").write_text("old-pod\n")
    result = run([POD / "create_pod.sh", "2"], env=fake.env)
    assert result.returncode == 4
    assert fake.creates() == []
    assert (fake.state / "pod.id").read_text() == "old-pod\n"


def test_listed_labmate_bench_pod_refuses_before_any_create(fake):
    fake.set_pods("abc999 labmate-bench\n")
    result = run([POD / "create_pod.sh", "2"], env=fake.env)
    assert result.returncode == 4
    assert "abc999" in result.stderr
    assert fake.creates() == []
    assert not (fake.state / "pod.id").exists()


def test_create_arms_hard_stop_with_hours_times_60(fake):
    result = run([POD / "create_pod.sh", "2"], env=fake.env)
    assert result.returncode == 0, result.stderr
    assert wait_for(fake.dir / "armed")
    assert fake.armed() == ["pod123xyz 120"]


def test_fractional_hours_arm_hard_stop_in_whole_minutes(fake):
    result = run([POD / "create_pod.sh", "0.5"], env=fake.env)
    assert result.returncode == 0, result.stderr
    assert wait_for(fake.dir / "armed")
    assert fake.armed() == ["pod123xyz 30"]


# --- hard_stop.sh --------------------------------------------------------------


def test_hard_stop_dry_run_describes_actions_and_calls_nothing(fake):
    result = run([POD / "hard_stop.sh", "--dry-run", "pod123xyz", "1"], env=fake.env)
    assert result.returncode == 0, result.stderr
    assert "remove pod pod123xyz" in result.stdout
    assert "tunnel" in result.stdout
    assert fake.calls() == []


def test_hard_stop_rejects_non_numeric_minutes(fake):
    result = run([POD / "hard_stop.sh", "--dry-run", "pod123xyz", "soon"], env=fake.env)
    assert result.returncode != 0
    assert fake.calls() == []


def test_zero_minute_run_removes_then_lists_and_logs_success(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode == 0, result.stderr
    calls = fake.calls()
    assert calls == ["remove pod pod123xyz", "get pod"]
    assert fake.pods() == ""
    log = (fake.state / "hard_stop.log").read_text()
    assert "removed and confirmed gone" in log
    assert fake.pkill_calls(), "cleanup should still run"


def test_now_flag_skips_the_wait_even_with_minutes(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    start = time.time()
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "5"], env=fake.env, timeout=30)
    assert result.returncode == 0, result.stderr
    assert time.time() - start < 20
    assert fake.pods() == ""


def test_remove_failing_twice_then_succeeding_is_retried(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_remove_fails(2)
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode == 0, result.stderr
    removes = [c for c in fake.calls() if c.startswith("remove pod")]
    assert len(removes) == 3
    assert fake.pods() == ""


def test_pod_never_removed_exits_nonzero_loudly_and_still_cleans_up(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_remove_fails(999)
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode != 0
    removes = [c for c in fake.calls() if c.startswith("remove pod")]
    assert len(removes) >= 3
    log = (fake.state / "hard_stop.log").read_text()
    assert "NOT REMOVED" in log
    assert fake.pkill_calls(), "cleanup must run even when removal failed"


# --- tunnel.sh ----------------------------------------------------------------


def test_tunnel_forwards_only_the_model_port():
    result = run([POD / "tunnel.sh", "--print-cmd", "1.2.3.4", "2222"])
    assert result.returncode == 0, result.stderr
    assert "-L 18000:127.0.0.1:8000" in result.stdout
    assert "18080" not in result.stdout and "8080" not in result.stdout
    assert result.stdout.count("-L ") == 1
    assert "root@1.2.3.4" in result.stdout
    assert "-p 2222" in result.stdout


# --- pinned inputs -----------------------------------------------------------------


def test_models_lock_pins_the_two_ggufs_to_full_revisions():
    lines = [
        line.split()
        for line in (POD / "models.lock").read_text().splitlines()
        if line.strip() and not line.startswith("#")
    ]
    assert lines == [
        [
            "unsloth/Qwen3.8-27B-GGUF@4af51b3542f775b0a8e4b310bfb3f17e01c306c9",
            "Qwen3.8-27B-UD-Q4_K_M.gguf",
        ],
        [
            "unsloth/gemma-4-26B-A4B-it-GGUF@c099eb48e663fd284577b04978a94ffccb261841",
            "gemma-4-26B-A4B-it-UD-Q4_K_XL.gguf",
        ],
    ]


def test_setup_uses_pinned_llama_cpp_urls():
    text = (POD / "setup.sh").read_text()
    assert "github.com/ggml-org/llama.cpp/releases/download/b12942" in text
    assert "llama-b12942-bin-ubuntu-cuda-12.8-x64.tar.gz" in text
    assert "cudart-llama-b12942-bin-ubuntu-cuda-12.8-x64.tar.gz" in text


def test_pod_state_dir_is_gitignored():
    gitignore = (BENCH.parent / ".gitignore").read_text().splitlines()
    assert "bench/.pod/" in gitignore


def test_pkill_patterns_use_the_bracket_form():
    # A literal 'labmate' inside a pkill -f pattern would match the killer's own
    # command line. The bracket form 'labmat[e]' does not match itself.
    for script in POD.glob("*.sh"):
        for line in script.read_text().splitlines():
            if " -f '" in line:
                assert "labmat[e]" in line, line


# --- fix round 2: caffeinate and logging must never gate the remove ---------------


def test_failing_caffeinate_does_not_stop_the_timer_or_the_remove(fake, tmp_path):
    caf = tmp_path / "caf"
    caf.mkdir()
    exe = caf / "caffeinate"
    exe.write_text("#!/usr/bin/env bash\nexit 1\n")
    exe.chmod(0o755)
    fake.set_pods("pod123xyz labmate-bench\n")
    env = dict(fake.env, PATH=f"{caf}{os.pathsep}{fake.env['PATH']}")
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=env, timeout=30)
    assert result.returncode == 0, result.stderr
    assert fake.calls() == ["remove pod pod123xyz", "get pod"]
    assert fake.pods() == ""


def test_unwritable_state_dir_still_removes_and_confirms(fake, tmp_path):
    locked = tmp_path / "locked"
    locked.mkdir()
    locked.chmod(0o500)
    try:
        fake.set_pods("pod123xyz labmate-bench\n")
        env = dict(fake.env, BENCH_POD_STATE=str(locked / "state"))
        result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=env, timeout=30)
    finally:
        locked.chmod(0o700)
    assert result.returncode == 0, result.stderr
    assert fake.calls() == ["remove pod pod123xyz", "get pod"]
    assert fake.pods() == ""


def test_unwritable_state_dir_retries_and_fails_loudly_when_pod_never_goes(fake, tmp_path):
    locked = tmp_path / "locked"
    locked.mkdir()
    locked.chmod(0o500)
    try:
        fake.set_pods("pod123xyz labmate-bench\n")
        fake.set_remove_fails(999)
        env = dict(fake.env, BENCH_POD_STATE=str(locked / "state"))
        result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=env, timeout=30)
    finally:
        locked.chmod(0o700)
    assert result.returncode == 1
    removes = [c for c in fake.calls() if c.startswith("remove pod")]
    assert len(removes) >= 3
    assert fake.calls()[-1] == "get pod"
    assert fake.pkill_calls(), "cleanup must still run"


# --- I6: the hard stop is as strong as the billing rule ------------------------------


def test_removal_retries_with_backoff_until_the_pod_is_gone(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_remove_fails(5)  # more than the old 3 immediate tries
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode == 0, result.stderr
    removes = [c for c in fake.calls() if c.startswith("remove pod")]
    assert len(removes) == 6
    assert fake.pods() == ""
    assert fake.notifications() == []
    assert "removed and confirmed gone" in (fake.state / "hard_stop.log").read_text()


def test_a_pod_still_listed_after_a_clean_remove_is_retried(fake):
    # remove exits 0 but the pod stays listed for one more round (eventual consistency)
    fake.set_pods("pod123xyz labmate-bench\n")
    stubborn = fake.dir / "stubborn"
    stubborn.write_text("1")
    wrapper = Path(fake.env["PATH"].split(os.pathsep)[0]) / "runpodctl"
    original = wrapper.read_text()
    wrapper.write_text(
        original.replace(
            '    grep -v "^$3 " "$PODS" > "$PODS.tmp" || true',
            '    if [ "$(cat "$FAKE_DIR/stubborn" 2>/dev/null)" = 1 ]; then echo 0 > "$FAKE_DIR/stubborn"; echo "removed $3"; exit 0; fi\n'
            '    grep -v "^$3 " "$PODS" > "$PODS.tmp" || true',
        )
    )
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode == 0, result.stderr
    removes = [c for c in fake.calls() if c.startswith("remove pod")]
    assert len(removes) == 2
    assert fake.pods() == ""


def test_pod_that_never_goes_fires_a_macos_notification_and_logs_loudly(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_remove_fails(999)
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode == 1
    (call,) = fake.notifications()
    assert "display notification" in call and "pod123xyz" in call
    log = (fake.state / "hard_stop.log").read_text()
    assert "LOUD" in log and "NOT REMOVED" in log
    assert fake.pkill_calls(), "cleanup must still run"


def test_hard_stop_is_armed_in_its_own_session_and_verified_alive(fake):
    result = run([POD / "create_pod.sh", "2"], env=fake.env)
    assert result.returncode == 0, result.stderr
    assert wait_for(fake.dir / "armed.pids")
    pid = int((fake.dir / "armed.pids").read_text().split()[0])
    assert int((fake.state / "hard_stop.pid").read_text()) == pid
    # own session: the timer's session id is its own pid, not the script's
    sid = subprocess.run(
        ["ps", "-o", "sess=,pgid=", "-p", str(pid)], capture_output=True, text=True
    ).stdout.split()
    parent_pgid = os.getpgid(os.getpid())
    assert sid and int(sid[1]) != parent_pgid
    assert int(sid[1]) == pid, f"timer is not its own group leader: {sid}"


def test_dead_hard_stop_deletes_the_pod_and_fails(fake, tmp_path):
    dead = fake.dir.parent / "bin" / "dead-arm"
    dead.write_text(RECORDER_DEAD)
    dead.chmod(0o755)
    env = dict(fake.env, HARD_STOP_BIN=str(dead), HARD_STOP_ARM_WAIT=DEAD_ARM_WAIT)
    result = run([POD / "create_pod.sh", "2"], env=env)
    assert result.returncode == 6, (result.returncode, result.stderr)
    assert "hard stop is not running" in result.stderr
    assert "remove pod pod123xyz" in fake.calls()
    assert fake.pods() == ""
    assert not (fake.state / "pod.id").exists()


def test_dead_hard_stop_that_cannot_delete_the_pod_says_so_loudly(fake):
    dead = fake.dir.parent / "bin" / "dead-arm"
    dead.write_text(RECORDER_DEAD)
    dead.chmod(0o755)
    fake.set_remove_fails(999)
    env = dict(fake.env, HARD_STOP_BIN=str(dead), HARD_STOP_ARM_WAIT=DEAD_ARM_WAIT)
    result = run([POD / "create_pod.sh", "2"], env=env)
    assert result.returncode == 6
    assert "STILL RUNNING" in result.stderr
    assert (fake.state / "pod.id").exists(), "keep the record so nothing else rents a pod"


DEAD_ARM_WAIT = "2"  # a dead timer only gets more time to die; under load 0.3 s is a race


def _dead_arm(fake):
    dead = fake.dir.parent / "bin" / "dead-arm"
    dead.write_text(RECORDER_DEAD)
    dead.chmod(0o755)
    return dead


def _abort_with_listing(fake, mode, timeout=60):
    dead = _dead_arm(fake)
    fake.set_list_mode(mode, ok=1)  # the pre-create listing is good, the later ones are not
    # FAKE_MODE=ok: the first GPU succeeds, so no listing happens between the create and the abort.
    env = dict(fake.env, HARD_STOP_BIN=str(dead), FAKE_MODE="ok", HARD_STOP_ARM_WAIT=DEAD_ARM_WAIT)
    return run([POD / "create_pod.sh", "2"], env=env, timeout=timeout)


def _assert_unknown_and_recorded(fake, result):
    assert result.returncode == 6, (result.returncode, result.stderr)
    assert "UNKNOWN" in result.stderr
    assert "nothing is billing" not in result.stderr
    assert "runpodctl remove pod pod123xyz" in result.stderr
    assert "runpodctl get pod" in result.stderr
    assert (fake.state / "pod.id").exists(), "keep the record: the pod may still be billing"


def test_abort_with_failing_listing_keeps_record_and_says_unknown(fake):
    result = _abort_with_listing(fake, "fail")
    _assert_unknown_and_recorded(fake, result)


def test_abort_with_headerless_listing_is_not_trusted(fake):
    result = _abort_with_listing(fake, "headerless")
    _assert_unknown_and_recorded(fake, result)


def test_abort_with_hung_listing_is_bounded(fake):
    start = time.time()
    result = _abort_with_listing(fake, "hang", timeout=30)
    assert time.time() - start < 30
    assert result.returncode == 6, (result.returncode, result.stderr)
    assert "UNKNOWN" in result.stderr
    assert (fake.state / "pod.id").exists()


def test_create_refuses_when_the_listing_has_no_header(fake):
    fake.set_list_mode("headerless")
    result = run([POD / "create_pod.sh", "2"], env=fake.env)
    assert result.returncode == 5, (result.returncode, result.stderr)
    assert fake.creates() == []


def test_create_with_hung_listing_is_bounded(fake):
    fake.set_list_mode("hang")
    start = time.time()
    result = run([POD / "create_pod.sh", "2"], env=fake.env, timeout=30)
    assert time.time() - start < 15
    assert result.returncode == 5, (result.returncode, result.stderr)
    assert fake.creates() == []


def test_call_timeout_kills_a_command_that_ignores_sigalrm(fake):
    # The real runpodctl is a Go binary: it ignores SIGALRM, so alarm+exec cannot stop it.
    stubborn = fake.dir.parent / "stubborn-bin"
    stubborn.mkdir()
    exe = stubborn / "runpodctl"
    exe.write_text(
        '#!/usr/bin/env bash\ntrap \'\' ALRM TERM\necho "$*" >> "$FAKE_LOG"\nexec sleep 30\n'
    )
    exe.chmod(0o755)
    env = dict(fake.env, PATH=f"{stubborn}{os.pathsep}{fake.env['PATH']}")
    start = time.time()
    result = run([POD / "create_pod.sh", "2"], env=env, timeout=30)
    assert time.time() - start < 15
    assert result.returncode == 5, (result.returncode, result.stderr)  # counted as a failed listing
    assert fake.creates() == []


def test_hard_stop_headerless_listing_is_never_confirmed_gone(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_list_mode("headerless")
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert result.returncode == 1, (result.returncode, result.stderr)
    log = (fake.state / "hard_stop.log").read_text()
    assert "removed and confirmed gone" not in log
    assert "NOT CONFIRMED" in log
    assert fake.notifications()
    assert fake.pkill_calls()


def test_hard_stop_hung_remove_is_bounded_and_cleanup_still_runs(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_remove_mode("hang")
    start = time.time()
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert time.time() - start < 30
    assert result.returncode == 1, (result.returncode, result.stderr)
    assert "NOT REMOVED" in (fake.state / "hard_stop.log").read_text()
    assert fake.pkill_calls()


def test_hard_stop_hung_listing_is_bounded_and_cleanup_still_runs(fake):
    fake.set_pods("pod123xyz labmate-bench\n")
    fake.set_list_mode("hang")
    start = time.time()
    result = run([POD / "hard_stop.sh", "--now", "pod123xyz", "0"], env=fake.env, timeout=30)
    assert time.time() - start < 30
    assert result.returncode == 1, (result.returncode, result.stderr)
    log = (fake.state / "hard_stop.log").read_text()
    assert "NOT REMOVED" in log and "removed and confirmed gone" not in log
    assert fake.pkill_calls()


def test_create_tells_the_owner_the_pod_side_backstop_minutes(fake):
    result = run([POD / "create_pod.sh", "2"], env=fake.env)
    assert result.returncode == 0, result.stderr
    assert "BACKSTOP_MINUTES=135" in result.stderr  # 2 h * 60 + 15
    assert "BACKSTOP_MINUTES" not in result.stdout
    half = run([POD / "create_pod.sh", "--dry-run", "0.5"], env=fake.env)
    assert "BACKSTOP_MINUTES=45" in half.stdout


TIMEOUT_SHIM = """#!/bin/sh
# Drops `-k N` and the duration, then runs the command.
if [ "$1" = -k ]; then shift 2; fi
shift
exec "$@"
"""


def _install_timeout_shim(fake):
    shim = Path(fake.env["PATH"].split(os.pathsep)[0]) / "timeout"
    shim.write_text(TIMEOUT_SHIM)
    shim.chmod(0o755)


def _backstop_env(fake, tmp_path, **extra):
    fake.set_pods("podX labmate-bench\n")
    _install_timeout_shim(fake)
    env = dict(
        fake.env,
        BACKSTOP_MINUTES="0",
        BACKSTOP_RETRY_S="0",
        RUNPOD_POD_ID="podX",
        W=str(tmp_path / "w"),
    )
    env.update(extra)
    return env


def _wait_for_call(fake, call, timeout=5.0):
    deadline = time.time() + timeout
    while call not in fake.calls() and time.time() < deadline:
        time.sleep(0.05)
    return call in fake.calls()


def test_setup_backstop_deletes_the_pod_after_the_delay(fake, tmp_path):
    result = run(
        [POD / "setup.sh", "--backstop-only"], env=_backstop_env(fake, tmp_path), timeout=30
    )
    assert result.returncode == 0, result.stderr
    assert "backstop" in result.stdout
    assert _wait_for_call(fake, "pod delete podX")
    assert not any("stop pod" in c for c in fake.calls())


def test_setup_backstop_falls_back_to_legacy_remove(fake, tmp_path):
    fake.set_delete_fails(99)
    result = run(
        [POD / "setup.sh", "--backstop-only"], env=_backstop_env(fake, tmp_path), timeout=30
    )
    assert result.returncode == 0, result.stderr
    assert _wait_for_call(fake, "remove pod podX")
    assert "pod delete podX" in fake.calls()


def test_setup_backstop_refuses_without_a_pod_id(fake, tmp_path):
    env = dict(_backstop_env(fake, tmp_path), RUNPOD_POD_ID=None)
    result = run([POD / "setup.sh", "--backstop-only"], env=env, timeout=30)
    assert result.returncode == 64, (result.returncode, result.stderr)
    assert result.stderr.strip()
    time.sleep(0.3)
    assert fake.calls() == []
    assert not (tmp_path / "w").exists(), "nothing may be created before the id is checked"


def test_setup_backstop_arms_when_authorized(fake, tmp_path):
    result = run(
        [POD / "setup.sh", "--backstop-only"], env=_backstop_env(fake, tmp_path), timeout=30
    )
    assert result.returncode == 0, result.stderr
    assert "backstop armed" in result.stdout
    assert "read access to pod podX verified" in result.stdout
    assert "get pod podX" in fake.calls()
    assert _wait_for_call(fake, "pod delete podX")


def test_setup_backstop_refuses_loudly_when_unauthorized(fake, tmp_path):
    (fake.dir / "get_unauthorized").write_text("")
    result = run(
        [POD / "setup.sh", "--backstop-only"], env=_backstop_env(fake, tmp_path), timeout=30
    )
    assert result.returncode == 65, (result.returncode, result.stderr)
    assert (
        "BACKSTOP NOT ARMED: runpodctl on this pod cannot read pod podX (Error: Unauthorized). "
        "The Mac-side hard stop is the only timer." in result.stderr
    )
    time.sleep(1.0)  # the delay is 0 s: a wrongly armed timer would have fired by now
    assert not any(c.startswith(("pod delete", "remove pod")) for c in fake.calls())


def _assert_refused(fake, tmp_path, quoted=None):
    result = run(
        [POD / "setup.sh", "--backstop-only"], env=_backstop_env(fake, tmp_path), timeout=30
    )
    assert result.returncode == 65, (result.returncode, result.stderr)
    assert "BACKSTOP NOT ARMED" in result.stderr
    if quoted:
        assert f"({quoted})" in result.stderr, result.stderr
    time.sleep(1.0)
    assert not any(c.startswith(("pod delete", "remove pod")) for c in fake.calls())


def test_setup_backstop_refuses_on_empty_probe_output(fake, tmp_path):
    fake.set_list_mode("empty")
    _assert_refused(
        fake,
        tmp_path,
        "warning: 'runpodctl get pod' is deprecated, use 'runpodctl pod list' instead",
    )


def test_setup_backstop_refuses_when_listing_lacks_the_pod(fake, tmp_path):
    env_pods = "otherPod labmate-bench\n"
    result_env = _backstop_env(fake, tmp_path)
    fake.set_pods(env_pods)
    result = run([POD / "setup.sh", "--backstop-only"], env=result_env, timeout=30)
    assert result.returncode == 65, (result.returncode, result.stderr)
    assert "BACKSTOP NOT ARMED" in result.stderr
    time.sleep(1.0)
    assert not any(c.startswith(("pod delete", "remove pod")) for c in fake.calls())


@pytest.mark.parametrize(
    "body", ["error: unauthorized", '{"message": "request unauthorized", "code": 401}']
)
def test_setup_backstop_refuses_lowercase_unauthorized(fake, tmp_path, body):
    (fake.dir / "get_unauthorized").write_text(body)
    _assert_refused(fake, tmp_path, body)


@pytest.mark.parametrize(
    "mode,quoted",
    [("headerless", "Error: unauthorized"), ("fail", "Error: request failed")],
)
def test_setup_backstop_refusal_quotes_the_error_line_not_the_warning(fake, tmp_path, mode, quoted):
    fake.set_list_mode(mode)
    _assert_refused(fake, tmp_path, quoted)


@pytest.mark.parametrize(
    "mode,quoted",
    [
        ("listed_unauthorized", "request was unauthorized for 2 other pods"),
        ("listed_error", "Error: could not fetch cost data"),
    ],
)
def test_setup_backstop_refuses_a_listing_with_the_pod_and_a_complaint(
    fake, tmp_path, mode, quoted
):
    fake.set_list_mode(mode)
    _assert_refused(fake, tmp_path, quoted)


def test_setup_backstop_refuses_when_timeout_is_absent(fake, tmp_path):
    if shutil.which("timeout", path=os.environ["PATH"]):
        pytest.skip("a real timeout is on PATH")
    env = _backstop_env(fake, tmp_path)
    (Path(env["PATH"].split(os.pathsep)[0]) / "timeout").unlink()
    result = run([POD / "setup.sh", "--backstop-only"], env=env, timeout=30)
    assert result.returncode == 65, (result.returncode, result.stderr)
    assert "no timeout command, so the delete could hang" in result.stderr
    assert "BACKSTOP NOT ARMED" in result.stderr
    assert fake.calls() == []


def test_setup_backstop_refuses_when_the_listing_fails(fake, tmp_path):
    fake.set_list_mode("fail")
    result = run(
        [POD / "setup.sh", "--backstop-only"], env=_backstop_env(fake, tmp_path), timeout=30
    )
    assert result.returncode == 65, (result.returncode, result.stderr)
    assert "BACKSTOP NOT ARMED" in result.stderr


SLEEP_SHIM = """#!/bin/sh
echo "$$ $PPID $1" >> "$FAKE_DIR/sleep.log"
exec /bin/sleep "$@"
"""


def test_setup_backstop_minutes_with_leading_zero(fake, tmp_path):
    shim = Path(fake.env["PATH"].split(os.pathsep)[0]) / "sleep"
    shim.write_text(SLEEP_SHIM)
    shim.chmod(0o755)
    env = _backstop_env(fake, tmp_path, BACKSTOP_MINUTES="08")
    log = fake.dir / "sleep.log"
    try:
        result = run([POD / "setup.sh", "--backstop-only"], env=env, timeout=30)
        assert result.returncode == 0, result.stderr
        assert "value too great" not in result.stderr
        assert "deletes itself in 08 min" in result.stdout
        deadline = time.time() + 5
        while time.time() < deadline and not log.exists():
            time.sleep(0.05)
        assert log.read_text().split()[2] == "480"  # read in base 10, not as invalid octal
    finally:
        if log.exists():
            words = log.read_text().split()
            # the parent sh runs the delete loop: kill it first, then the sleep itself
            for pid in (words[1], words[0]):
                try:
                    os.kill(int(pid), 15)
                except ProcessLookupError:
                    pass


def test_setup_never_uses_runpodctl_stop():
    text = (POD / "setup.sh").read_text()
    assert "stop pod" not in text
    assert "pod stop" not in text


def test_setup_backstop_is_off_without_the_variable_and_rejects_junk(fake, tmp_path):
    env = dict(fake.env, W=str(tmp_path / "w"))
    env.pop("BACKSTOP_MINUTES", None)
    off = run([POD / "setup.sh", "--backstop-only"], env=env, timeout=30)
    assert off.returncode == 0 and "backstop" not in off.stdout
    bad = run(
        [POD / "setup.sh", "--backstop-only"], env=dict(env, BACKSTOP_MINUTES="soon"), timeout=30
    )
    assert bad.returncode == 64
    time.sleep(0.3)
    assert fake.calls() == []


# --- M5: server-info.json records the real command ------------------------------------

FAKE_LLAMA = """#!/usr/bin/env bash
printf '%s\\n' "$@" > "$W/llama_argv.txt"
echo $$ >> "$W/llama.pids"
if [ -z "$FAKE_NO_NCTX" ]; then echo "slot init: id 0 | n_ctx_slot = 65536"; fi
exec sleep 60
"""


@pytest.fixture
def serve_env(fake, tmp_path):
    w = tmp_path / "w"
    llama = w / "llama2" / "llama-b12942"
    llama.mkdir(parents=True)
    exe = llama / "llama-server"
    exe.write_text(FAKE_LLAMA)
    exe.chmod(0o755)
    (w / "gguf").mkdir()
    (w / "gguf" / "x.gguf").write_bytes(b"gguf-bytes")
    bindir = Path(fake.env["PATH"].split(os.pathsep)[0])
    for name, body in {
        "curl": '#!/bin/sh\necho \'{"status":"ok"}\'\n',
        "pkill": "#!/bin/sh\nexit 0\n",
        "sha256sum": "#!/bin/sh\necho 'abc123  -'\n",
    }.items():
        (bindir / name).write_text(body)
        (bindir / name).chmod(0o755)
    env = dict(fake.env, W=str(w), SERVE_SETTLE_S="0")
    yield env, w
    pids = w / "llama.pids"
    if pids.exists():
        for pid in pids.read_text().split():
            try:
                os.kill(int(pid), 15)
            except (ProcessLookupError, ValueError):
                pass


def test_server_info_records_the_full_launch_argv(serve_env):
    env, w = serve_env
    result = run(
        [POD / "serve.sh", "x.gguf", "--temp", "1.0", "--top-k", "20"], env=env, timeout=60
    )
    assert result.returncode == 0, result.stderr
    info = json.loads((w / "server-info.json").read_text())
    launched = (w / "llama_argv.txt").read_text().splitlines()
    assert info["argv"][1:] == launched, "info must be exactly what llama-server received"
    assert info["argv"][0].endswith("llama-server")
    assert launched[-4:] == ["--temp", "1.0", "--top-k", "20"]  # trailing sampler args included
    assert info["flags"] == " ".join(launched)
    assert info["n_ctx_slot"] == 65536
    assert info["gguf_sha256"] == "abc123"


def test_missing_n_ctx_slot_is_an_error_not_zero(serve_env):
    env, w = serve_env
    result = run([POD / "serve.sh", "x.gguf"], env=dict(env, FAKE_NO_NCTX="1"), timeout=60)
    assert result.returncode != 0
    assert "n_ctx_slot" in result.stderr
    assert not (w / "server-info.json").exists()


# --- r37: pip refuses on a PEP 668 image ------------------------------------------

SETUP_FAKES = {
    "curl": r"""#!/usr/bin/env bash
while [ $# -gt 0 ]; do
  if [ "$1" = "-o" ]; then : > "$2"; fi
  shift
done
""",
    "tar": r"""#!/usr/bin/env bash
mkdir -p llama-b12942 cudart-llama-b12942-bin-ubuntu-cuda-12.8-x64
""",
    "apt-get": "#!/usr/bin/env bash\nexit 0\n",
    "openssl": "#!/usr/bin/env bash\necho deadbeef\n",
    "git": r"""#!/usr/bin/env bash
for a in "$@"; do last=$a; done
mkdir -p "$last"
""",
    "pip": r"""#!/usr/bin/env bash
echo "pip $* PIP_BREAK_SYSTEM_PACKAGES=${PIP_BREAK_SYSTEM_PACKAGES-unset}" >> "$FAKE_PIP_LOG"
if [ "${PIP_BREAK_SYSTEM_PACKAGES:-}" != 1 ]; then
  case " $* " in
    *" --break-system-packages "*) exit 0 ;;
  esac
  echo "error: externally-managed-environment" >&2
  exit 1
fi
""",
    "python3": r"""#!/usr/bin/env bash
echo "python3 $*" >> "$FAKE_PY_LOG"
if [ "$1" = "-" ]; then cat > /dev/null; fi
if [ "$1" = "-m" ] && [ "$2" = "venv" ]; then
  mkdir -p "$3/bin"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$3/bin/pip"
  printf '#!/usr/bin/env bash\nexit 0\n' > "$3/bin/python"
  chmod +x "$3/bin/pip" "$3/bin/python"
fi
exit 0
""",
}


def test_setup_pip_install_survives_an_externally_managed_python(tmp_path):
    bindir = tmp_path / "bin"
    bindir.mkdir()
    for name, body in SETUP_FAKES.items():
        exe = bindir / name
        exe.write_text(body)
        exe.chmod(0o755)
    w = tmp_path / "w"
    lock = tmp_path / "models.lock"
    lock.write_text("org/repo@" + "a" * 40 + " m.gguf\n")
    env = {
        "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}",
        "W": str(w),
        "BACKSTOP_MINUTES": None,
        "PIP_BREAK_SYSTEM_PACKAGES": None,
        "FAKE_PIP_LOG": str(tmp_path / "pip.log"),
        "FAKE_PY_LOG": str(tmp_path / "py.log"),
    }
    result = run([POD / "setup.sh", lock], env=env, timeout=60)
    assert result.returncode == 0, result.stderr
    assert "GGUF_DONE" in (w / "logs" / "setup.log").read_text()
    pip_lines = (tmp_path / "pip.log").read_text().splitlines()
    hf = [line for line in pip_lines if "huggingface-hub==1.16.1" in line]
    assert hf and all(line.endswith("PIP_BREAK_SYSTEM_PACKAGES=1") for line in hf), pip_lines


def test_setup_no_longer_starts_searxng(tmp_path):
    text = (POD / "setup.sh").read_text()
    for needle in ("git clone", "searx.webapp", "searxng-src", "searx-pyenv", "pybind11"):
        assert needle not in text
    bindir = tmp_path / "bin"
    bindir.mkdir()
    for name, body in SETUP_FAKES.items():
        exe = bindir / name
        exe.write_text(body)
        exe.chmod(0o755)
    w = tmp_path / "w"
    lock = tmp_path / "models.lock"
    lock.write_text("org/repo@" + "a" * 40 + " m.gguf\n")
    env = {
        "PATH": f"{bindir}{os.pathsep}{os.environ['PATH']}",
        "W": str(w),
        "BACKSTOP_MINUTES": None,
        "PIP_BREAK_SYSTEM_PACKAGES": None,
        "FAKE_PIP_LOG": str(tmp_path / "pip.log"),
        "FAKE_PY_LOG": str(tmp_path / "py.log"),
    }
    result = run([POD / "setup.sh", lock], env=env, timeout=60)
    assert result.returncode == 0, result.stderr
    assert "searx" not in result.stdout.lower()
    assert not (w / "searxng").exists()
    assert not (w / "logs" / "searxng-setup.log").exists()
    assert "venv" not in (tmp_path / "py.log").read_text()
    assert "pybind11" not in (tmp_path / "pip.log").read_text()
