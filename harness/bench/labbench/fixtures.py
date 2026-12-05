"""Reset a benchmark workspace to the fixture files."""

import shutil
from pathlib import Path

FIXTURE_DIR = Path(__file__).resolve().parent.parent / "fixtures"
FIXTURE_NAMES = ("ab_buggy.py", "ab_factorial.py", "ab_multi.py", "ab_off.py")


def reset(ws: Path) -> None:
    """Empty `ws` (creating it if needed) and write every fixture file into it."""
    ws = Path(ws)
    ws.mkdir(parents=True, exist_ok=True)
    for child in ws.iterdir():
        if child.is_dir() and not child.is_symlink():
            shutil.rmtree(child)
        else:
            child.unlink()
    for name in FIXTURE_NAMES:
        shutil.copyfile(FIXTURE_DIR / name, ws / name)
