"""Launch the unchanged T13 tool in this Windows workspace.

Under the workspace token, Python 3.12's private 0700 temporary directories
cannot be accessed after creation. Inherit the workspace ACL for T13's temp
directories and keep their normal exclusive creation and cleanup semantics.
"""

import os
from pathlib import Path
import runpy
import sys
import tempfile
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[1]
TEMP_ROOT = ROOT / "runs" / "work"


def workspace_mkdtemp(suffix=None, prefix=None, dir=None):
    parent = Path(dir).resolve() if dir is not None else TEMP_ROOT
    if not parent.is_relative_to(ROOT):
        raise ValueError(f"Temporary directory must stay in the workspace: {parent}")
    for _ in range(100):
        path = parent / ((prefix or "tmp") + uuid4().hex[:12] + (suffix or ""))
        try:
            path.mkdir()
        except FileExistsError:
            continue
        return str(path)
    raise FileExistsError(f"Could not allocate temporary directory in {parent}")


if __name__ == "__main__":
    if os.name == "nt":
        TEMP_ROOT.mkdir(parents=True, exist_ok=True)
        tempfile.mkdtemp = workspace_mkdtemp
    entry = ROOT / "tools" / "train_4399.py"
    sys.path.insert(0, str(entry.parent))
    runpy.run_path(str(entry), run_name="__main__")
