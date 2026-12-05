"""Run one goal predicate against a candidate module. Invoked as `python -I candidate_check.py
<candidate.py> <predicate>` so a looping or crashing candidate cannot take the runner with it.

Prints one `LABBENCH_RESULT <json>` line: {"fixed": bool} or {"fixed": false, "err": "..."}.
"""

import importlib.util
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from labbench import checks  # noqa: E402


def main() -> None:
    candidate, predicate_name = sys.argv[1], sys.argv[2]
    try:
        spec = importlib.util.spec_from_file_location("labbench_candidate", candidate)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        result = {"fixed": bool(getattr(checks, predicate_name)(module))}
    except Exception as exc:  # a broken candidate is a failed check
        result = {"fixed": False, "err": repr(exc)[:200]}
    print(checks.RESULT_MARKER + json.dumps(result))


main()
