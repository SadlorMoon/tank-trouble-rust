"""Only synthetic local reports; test CLI, mirror status and denominators together."""
from contextlib import redirect_stdout, redirect_stderr
from io import StringIO
from pathlib import Path
import json
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent / "benchmarks"))
import _common
import eval_4399_bot as ev
import weapon_drills as drills
import cricket_tournament as cricket
import draw_cost


def result(seat=None, **fault):
    rows = [dict(slot=s, invalid_replies=0, timeouts=0, crashed_at=None) for s in (0, 1)]
    if seat is not None:
        rows[seat].update(fault)
    return {"scores": [1, 0], "per_slot": rows,
            "thinking_budget": {"timeout_ms": 17, "mode": "tightened"}}


class Benchmarks(unittest.TestCase):
    def check_cli(self, tool, args, reports, exit_ok, explicit=None):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "results.json"
            buf = StringIO()
            with redirect_stdout(buf), redirect_stderr(buf), \
                    patch.object(tool, "resolve_arena_cmd", return_value=["arena"]), \
                    patch.object(tool, "run_arena_telemetry",
                                 side_effect=[(r, None) for r in reports]) as arena:
                opts = args + ["--json-out", str(out)]
                if explicit is not None:
                    opts += ["--timeout-ms", str(explicit)]
                self.assertEqual(tool.main(opts) == 0, exit_ok, buf.getvalue())
            self.assertEqual(arena.call_count, len(reports))
            for call in arena.call_args_list:
                cmd = call.args[0]
                if explicit is None:
                    self.assertNotIn("--timeout-ms", cmd)
                else:
                    self.assertEqual(cmd[cmd.index("--timeout-ms")+1], str(explicit))
            self.assertIn("thinking_budget", buf.getvalue())
            self.assertIn("17", buf.getvalue())
            return json.loads(out.read_text(encoding="utf-8"))

    def test_mirror_and_threshold(self):
        opts = ["--bot", "laika", "--seeds", "1"]
        self.check_cli(ev, opts, [result(), result()], True)
        self.check_cli(ev, opts + ["--pass-win-rate", "60"], [result(), result()], False, 50)
        partial = self.check_cli(ev, opts, [result(), result(0, crashed_at=[1, 0])], False)
        self.assertEqual(partial["summary"]["win_rate_pct"], 100)
        self.assertEqual(list(partial["summary"]["pairs"].values()), ["incomplete"])
        for fault in ({"crashed_at": [1, 0]}, {"invalid_replies": 1},
                      {"timeouts": 1}):
            bad = self.check_cli(ev, opts, [result(1, **fault),result(0, **fault)], False)
            self.assertEqual(bad["summary"]["completed_rounds"], 0)
            self.assertEqual(bad["summary"]["invalid"], 2)
            self.assertFalse(bad["summary"]["passed"])
        slow = self.check_cli(ev, opts, [result(1, end_status="timeout"), result()], True)
        self.assertEqual(slow["summary"]["forfeits"], 0)
        self.assertEqual(slow["summary"]["end_warnings"], 1)
        self.assertEqual(slow["rounds"][0]["end_warnings"], [{"slot": 1, "end_status": "timeout"}])
        bad = self.check_cli(ev, opts, [result(0, timeouts=1), result()], False)
        self.assertEqual(bad["summary"]["losses"], 2)
        self.assertEqual(bad["summary"]["forfeits"], 1)

    def test_drills_tournament_and_malformed(self):
        self.assertEqual(_common.classify_round({}, 2)[0], "invalid")
        cases = [(drills, ["--bot", "laika", "--only", "bullet", "--fast"]),
                 (cricket, ["--roster", "A=laika,B=laika", "--rounds-per-pair", "1",
                            "--ffa-rounds", "0", "--no-curate"])]
        for tool, opts in cases:
            self.check_cli(tool, opts, [result(), result()], True)
            self.check_cli(tool, opts, [result(1, invalid_replies=1), result()], False, 17)
            self.check_cli(tool, opts, [result(0, crashed_at=[1, 0]),result(1, timeouts=1)], False)
        src = Path(drills.__file__).read_text(encoding="utf-8").lower()
        for banned in ("hints", "18-tick", "spinup", "mastery_pts", "score_to_grade"):
            self.assertNotIn(banned, src)



class BuildFolders(unittest.TestCase):
    def make(self, path):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("x")
        if not sys.platform.startswith("win"):
            path.chmod(0o755)
        return path

    def test_cargo_target_dir_wins_over_the_repo_target(self):
        exe = "tank_arena.exe" if _common.os.name == "nt" else "tank_arena"
        ex = "draw_cost.exe" if sys.platform == "win32" else "draw_cost"
        with tempfile.TemporaryDirectory() as tmp:
            root, own = Path(tmp) / "repo", Path(tmp) / "elsewhere"
            stale = self.make(root / "target" / "release" / exe)
            fresh = self.make(own / "release" / exe)
            self.make(root / "target" / "release" / "examples" / ex)
            fresh_ex = self.make(own / "release" / "examples" / ex)
            with patch.dict(_common.os.environ, {"CARGO_TARGET_DIR": str(own)}):
                self.assertEqual(_common.resolve_arena_cmd(None, root), [str(fresh)])
                self.assertEqual(draw_cost.find_exe(root), fresh_ex)
            env = {k: v for k, v in _common.os.environ.items() if k != "CARGO_TARGET_DIR"}
            with patch.dict(_common.os.environ, env, clear=True):
                self.assertEqual(_common.resolve_arena_cmd(None, root), [str(stale)])
            # An SDK's own bin and an explicit --arena still come first.
            sdk = self.make(root / "bin" / exe)
            with patch.dict(_common.os.environ, {"CARGO_TARGET_DIR": str(own)}):
                self.assertEqual(_common.resolve_arena_cmd(None, root), [str(sdk)])
                self.assertEqual(_common.resolve_arena_cmd(str(stale), root), [str(stale)])


if __name__ == "__main__":
    unittest.main()
