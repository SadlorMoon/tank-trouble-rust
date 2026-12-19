"""T13 offline training: real ledger/files; small deterministic arena boundary fixtures."""
import contextlib
import io
import os
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
import unittest

sys.path.insert(0, str(Path(__file__).parent / "benchmarks"))
import train_4399 as t


def health(i):
    return {"slot": i, "crashed_at": None, "timeouts": 0, "end_status": "ok", "invalid_replies": 0}


def telemetry(case):
    n = len(case["seats"])
    teams = case.get("teams") or [None]*n
    seats = [{"team": teams[i],
              "say_submitted": 0, "say_sent": 0, "say_delivered": 0, "say_received": 0,
              "friendly_hits": 0, "friendly_kills": 0, "suicides": 0, "first_death": None,
              "crashed_at": None, "timeouts": 0, "invalid_replies": 0} for i in range(n)]
    items = []
    if case["draw"] is not None:
        items = [t.ITEMS[(case["draw"]+i*(case["mode"] == "different")) % 9] for i in range(n)]
    rules = dict(item_seed=t.DECK, item_index=case["draw"], team_chat=case["chat"], pool=t.ITEMS)
    scores = [0]*n
    return dict(rounds=1, seed=case["seed"], scores=scores, startup_ms=6, total_ticks=200, effective_rules=rules,
                per_slot=[health(i) for i in range(n)], thinking_budget=t.BUDGET, round_details=[
                    dict(seats=seats, initial_checksum="abc", layout_id="xyz", ticks=200, scores=scores, first_death=None,
                         mode=case["mode"], seed=case["seed"], item_mode=None, opening_items=items, attempts=[], events=[])])


def sample(case):
    doc = telemetry(case)
    return {"case": case, "seconds": 1, **t.inspect(doc, {k: v for k, v in doc.items() if k != "round_details"}, case)}


class TrainingTests(unittest.TestCase):
    def setUp(self):
        self.tmp = TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        top = Path(self.tmp.name)
        self.src, self.run = top/"bot", top/"ledger"
        self.src.mkdir()
        self.run.mkdir()
        self.binary = top/"arena"
        self.binary.write_bytes(b"fixture")
        (self.src/"bot.py").write_text("print('A')")
        (self.src/"requirements.txt").write_text("example==1")
        self.obj = t.snapshot(self.run, self.src, "python bot.py")

    def fresh_state(self, binary):
        """A new saver ledger whose objects live in self.run (where the snapshot is)."""
        (self.run/"fresh").mkdir()
        return t.init(self.run/"fresh", "saver", binary)

    def test_freeze_separates_commands_versions_and_dependencies(self):
        (self.src/"bot.py").write_text("print('B')")
        changed = t.snapshot(self.run, self.src, "python bot.py")
        new_cmd = t.snapshot(self.run, self.src, "python -u bot.py")
        self.assertEqual(len({v["id"] for v in (changed, self.obj, new_cmd)}), 3)
        path = t.verify_object(self.run, self.obj)
        self.assertEqual((path/"bot.py").read_text(), "print('A')")
        (path/"requirements.txt").write_text("changed")
        with self.assertRaises(ValueError):
            t.verify_object(self.run, self.obj)
        for cmd in ["", "python ../bot.py", "node absent.js", "python -c demo"]:
            with self.assertRaises(ValueError):
                t.snapshot(self.run, self.src, cmd)

    @unittest.skipIf(os.name == "nt", "可执行位只在 POSIX 上有意义")
    def test_direct_entry_must_be_executable(self):
        (self.src/"run.sh").write_text("#!/bin/sh\necho hi\n")
        with self.assertRaisesRegex(ValueError, "可执行"):
            t.snapshot(self.run, self.src, "./run.sh")
        (self.src/"run.sh").chmod(0o755)
        obj = t.snapshot(self.run, self.src, "./run.sh")
        self.assertTrue(os.access(t.verify_object(self.run, obj)/"run.sh", os.X_OK))

    def test_plan_has_no_evaluation_limit_and_fixed_items(self):
        # T23: the number of full evaluations is not capped by this tool; the package's
        # game budget (enforced by the arena) is the only limit, and the tier cannot change.
        d = self.run/"free"
        d.mkdir()
        state = t.init(d, "free", self.binary)
        state["versions"]["v0"] = self.obj
        for num in range(1, 7):
            cand = dict(self.obj, id=f"cand-{num}")
            job = t.start(d, state, "full", None, cand, t.DEFAULT_SEED, "classic")
            state = t.load(d/"training.json")
            self.assertEqual(state["full_count"], num)
            self.assertIsNone(state["best"])
            self.assertEqual(len(job["cases"]), 94)
            self.assertEqual(job["cases"][-17]["opponent"], "v"+str(num-1))
            # Every evaluation deals the same nine items in 3a and 3b.
            self.assertEqual([c["draw"] for c in job["cases"][28:46:2]], list(range(9)))
            self.assertEqual(job["cases"][29]["draw"], 0)
            with self.assertRaises(ValueError):
                t.start(d, state, "full", None, cand, t.DEFAULT_SEED, "classic")
            state["active"] = None
        with self.assertRaisesRegex(ValueError, "档位"):
            t.init(d, "saver", self.binary)
        job = t.start(d, state, "best", "v2", None, t.DEFAULT_SEED, "classic")
        self.assertEqual(state["best"], "v2")
        self.assertEqual(job["previous"], "v1")
        self.assertEqual(len(job["cases"]), 28)
        self.assertEqual(len(t.schedule("best", 2, "v1", 1)), 14)

    def test_budget_is_checked_before_a_job_is_charged(self):
        d = self.run/"saver"
        d.mkdir()
        state = t.init(d, "saver", self.binary)
        state["versions"]["v0"] = self.obj
        status = {"tier": "saver", "max_games": 400, "used_games": 350, "remaining_games": 50}
        with patch.object(t, "package_budget", return_value=status):
            with self.assertRaisesRegex(ValueError, "还剩 50 局，这次要 80 局"):
                t.start(d, state, "full", None, self.obj, t.DEFAULT_SEED, "classic", binary=self.binary)
            job = t.start(d, state, "coverage", "v0", None, t.DEFAULT_SEED, "classic", binary=self.binary)
        self.assertEqual(len(job["cases"]), 36)

    def test_saver_time_limit_is_checked_before_a_job_and_the_pace_is_shown(self):
        d = self.run/"timed"
        d.mkdir()
        state = t.init(d, "saver", self.binary)
        state["versions"]["v0"] = self.obj
        up = {"tier": "saver", "max_minutes": 30, "used_ms": 1_900_000, "remaining_ms": 0,
              "used_games": 120, "max_games": None, "remaining_games": None}
        with patch.object(t, "package_budget", return_value=up):
            with self.assertRaisesRegex(ValueError, "限时 30 分钟已到"):
                t.start(d, state, "coverage", "v0", None, t.DEFAULT_SEED, "classic", binary=self.binary)
        self.assertEqual(state["jobs"], [], "nothing is charged once the time is up")
        # Five minutes left; earlier jobs here took 4 s a game, so 36 games may not fit.
        state["jobs"].append({"actual_launches": 10, "seconds": 40.0})
        left = dict(up, used_ms=1_500_000, remaining_ms=300_000)
        out = io.StringIO()
        with patch.object(t, "package_budget", return_value=left), contextlib.redirect_stdout(out):
            t.start(d, state, "coverage", "v0", None, t.DEFAULT_SEED, "classic", binary=self.binary)
        self.assertIn("省钱档还剩 5 分 00 秒；这次 36 局（4 并发），按历史单局均值 4.0 秒 / 4 并发约 0 分 36 秒", out.getvalue())
        self.assertNotIn("停在半路", out.getvalue())
        self.assertEqual(t.effective_workers(4, max_seats=6), 2)
        self.assertEqual(t.effective_workers(4, max_seats=2, status={"max_parallel": 2}), 2)
        state["active"] = None
        state["jobs"][0]["seconds"] = 400.0
        out = io.StringIO()
        with patch.object(t, "package_budget", return_value=left), contextlib.redirect_stdout(out):
            t.start(d, state, "coverage", "v0", None, t.DEFAULT_SEED, "classic", binary=self.binary)
        self.assertIn("停在半路", out.getvalue())

    def test_a_job_stops_cleanly_when_the_arena_refuses_new_games(self):
        state = self.fresh_state(self.binary)
        state["versions"]["v0"] = self.obj
        src2 = Path(self.tmp.name) / "bot_v1"
        src2.mkdir()
        (src2 / "bot.py").write_text("# v1 diff\nprint('{}')\n", encoding="utf-8")
        cand = t.snapshot(self.run, src2, "python bot.py")
        job = t.start(self.run, state, "full", None, cand, 10, "classic")
        calls = []
        def run(directory, job, case, binary, attempt):
            calls.append(case)
            if len(calls) == 5:
                return dict(status="error", result=None, seconds=0.0, startup_ms=None, exit=3,
                            refused="省钱档限时 30 分钟……不能再开新局", faults=[{"error": "arena refused a new game"}])
            return sample(case)
        err = io.StringIO()
        with patch.object(t, "run_case", side_effect=run), contextlib.redirect_stdout(io.StringIO()), \
                contextlib.redirect_stderr(err):
            self.assertFalse(t.execute(self.run, state, self.binary))
        self.assertEqual(len(calls), 5, "no game is tried after the refusal")
        summary = t.load(self.run/job["id"]/"summary.json")
        self.assertEqual((summary["not_run"], summary["actual_launches"]), (90, 4))
        self.assertEqual(summary["groups"]["1"]["scheduled"], 14)
        self.assertEqual(summary["groups"]["4"]["valid"], 0)
        self.assertIsNone(state["active"], "the job is closed, not left to resume")
        self.assertEqual(state["versions"]["v1"], cand, "the frozen candidate stays")
        self.assertIn("没跑的局: 90", (self.run/job["id"]/"table.txt").read_text(encoding="utf-8"))
        self.assertIn("跑完 4 / 94 局就停了", err.getvalue())

    @unittest.skipIf(os.name == "nt", "fixture arena is a shell script")
    def test_the_refusal_message_is_kept_from_the_arena(self):
        arena = Path(self.tmp.name)/"refusing_arena"
        arena.write_text("#!/bin/sh\necho 'saver tier: the 30-minute limit is up' >&2\nexit 3\n")
        arena.chmod(0o755)
        state = self.fresh_state(arena)
        state["versions"]["v0"] = self.obj
        job = t.start(self.run, state, "debug", "v0", None, 5, "classic")
        row = t.run_case(self.run, job, job["cases"][0], arena, self.run/"probe"/"try-001")
        self.assertEqual(row["exit"], 3)
        self.assertEqual(row["refused"], "saver tier: the 30-minute limit is up")

    def test_saver_final_submission_boundary(self):
        early = dict(tier="saver", max_minutes=30, used_ms=1_679_999, remaining_ms=120_001)
        state = self.fresh_state(self.binary)
        state["versions"]["v0"] = self.obj
        t.save(self.run/"training.json", state)
        for args in (["--version", "v0"], ["--resume"]):
            err = io.StringIO()
            with patch.object(t, "package_budget", return_value=early), contextlib.redirect_stderr(err):
                code = t.main(["best", "--run", str(self.run), "--arena", str(self.binary), *args])
            self.assertEqual(code, 2)
            self.assertIn("28 分钟", err.getvalue())
            self.assertEqual(t.load(self.run/"training.json"), state)
        t.check_submission(dict(early, used_ms=1_680_000, remaining_ms=120_000), "saver")
        t.check_submission(None, "free")
        with self.assertRaises(ValueError):
            t.check_submission(None, "saver")

    def test_best_still_records_the_pick_after_the_time_is_up(self):
        state = self.fresh_state(self.binary)
        state["versions"]["v0"] = self.obj
        state["versions"]["v1"] = self.obj
        t.save(self.run/"training.json", state)
        up = {"tier": "saver", "max_minutes": 30, "used_ms": 1_900_000, "remaining_ms": 0,
              "used_games": 120, "max_games": None, "remaining_games": None}
        out = io.StringIO()
        with patch.object(t, "package_budget", return_value=up), contextlib.redirect_stdout(out):
            code = t.main(["best", "--run", str(self.run), "--version", "v1", "--arena", str(self.binary)])
        self.assertEqual(code, 0, out.getvalue())
        state = t.load(self.run/"training.json")
        self.assertEqual((state["best"], state["best_unmeasured"], state["jobs"]), ("v1", "v1", []))
        self.assertIn("已记下 best = v1", out.getvalue())
        self.assertIn("限时 30 分钟，还剩 0 分 00 秒", out.getvalue())

    def test_team_lineups_rotate_seats_and_score_the_whole_team(self):
        with self.assertRaises(ValueError):
            t.parse_lineup("me,me")
        with self.assertRaises(ValueError):
            t.parse_lineup("me|me")
        with self.assertRaises(ValueError):
            t.parse_lineup("me,bob|laika")
        with self.assertRaises(ValueError):
            t.parse_lineup("me,me,me,me,me|laika,laika,laika,laika")
        cases = t.schedule("teams", 1, "v3", 50, lineup="me,me|laika,laika|laika,laika", seeds=2)
        self.assertEqual(len(cases), 6)
        self.assertEqual([c["seats"] for c in cases[:3]], [
            ["v3", "v3", "laika", "laika", "laika", "laika"],
            ["laika", "laika", "laika", "laika", "v3", "v3"],
            ["laika", "laika", "v3", "v3", "laika", "laika"]])
        self.assertEqual(cases[1]["teams"], [0, 0, 1, 1, 2, 2])
        self.assertEqual(cases[1]["candidate_slots"], [4, 5])
        self.assertEqual(cases[1]["team_slots"], [4, 5])
        mixed = t.schedule("teams", 1, "v3", 50, lineup="me,laika|laika,laika", seeds=1)
        self.assertEqual(mixed[0]["candidate_slots"], [0])
        self.assertEqual(mixed[0]["team_slots"], [0, 1])
        doc = telemetry(mixed[0])
        doc["scores"] = [0, 1, 0, 0]  # the Laika teammate survived: the team won
        self.assertEqual(t.score(doc, mixed[0])[:2], ("normal", "win"))
        job = dict(kind="teams", version="v3", versions={"v3": self.obj}, cases=cases)
        result = t.summarize([sample(c) for c in cases], job)
        self.assertTrue(result["ok"], result["pair_and_draw_errors"])
        self.assertEqual(result["groups"]["say_on"]["opponent"], "me,me|laika,laika|laika,laika")
        broken = [sample(c) for c in cases]
        broken[2]["case"] = dict(broken[2]["case"], side=0)
        self.assertFalse(t.summarize(broken, job)["ok"])
        cmd = t.command_for(self.binary, cases[1], self.run, {"v3": self.obj}, self.run/"x.json")
        self.assertEqual(cmd[cmd.index("--teams")+1], "0,0,1,1,2,2")
        with self.assertRaisesRegex(ValueError, "v1"):
            d = self.run/"lineup"
            d.mkdir()
            state = t.init(d, "free", self.binary)
            state["versions"]["v3"] = self.obj
            t.start(d, state, "teams", "v3", None, 1, "classic", lineup="me,me|v1,v1")

    def test_resume_keeps_failures_and_same_ticket(self):
        # Only run three rows; record both a failure and an interrupted attempt on disk.
        (self.run / "runs").mkdir()
        state = t.init(self.run/"runs", "saver", self.binary)
        state["versions"]["v0"] = self.obj
        job = t.start(self.run, state, "full", None, self.obj, 10, "classic")
        job["cases"] = job["cases"][:4]
        root = self.run/job["id"]
        failed = dict(status="error", result=None, seconds=0.4, startup_ms=None, faults=[{"error": "fixture"}])
        t.save(root/"001/try-001/result.json", failed)
        t.save(root/"002/try-001/command.json", {})
        t.save(root/"002/try-001/timing.json", {"seconds": 0.3})
        t.save(self.run/"training.json", state)
        def run(directory, job, case, binary, attempt):
            r = sample(case)
            t.save(attempt/"result.json", r)
            return r
        with patch.object(t, "run_case", side_effect=run) as fake, contextlib.redirect_stdout(io.StringIO()):
            state = t.init(self.run, None, self.binary)
            self.assertFalse(t.execute(self.run, state, self.binary))
            self.assertEqual(fake.call_count, 3)
        summary = t.load(root/"summary.json")
        self.assertEqual((state["full_count"], state["active"]), (1, None))
        self.assertEqual(t.load(root/"001/try-001/result.json"), failed)
        self.assertTrue((root/"002/try-002/result.json").is_file())
        self.assertEqual(summary["actual_launches"], 5)
        self.assertEqual(summary["status"], {"normal": 3, "error": 1})
        self.assertAlmostEqual(summary["seconds"], 3.7)

    def test_scoring_every_seat_including_end_window(self):
        case = t.schedule("teams", 1, "v1", 1)[0]
        for slot in range(4):
            # 200 ticks: up to 2 timeouts (1 %, rounded up) keep the real score, a third forfeits.
            for k, v in [("crashed_at", [1, 1]), ("invalid_replies", 1), ("timeouts", 3)]:
                doc = telemetry(case)
                doc["per_slot"][slot][k] = v
                expected = ("forfeit", "loss") if slot < 2 else ("invalid", None)
                self.assertEqual(t.score(doc, case)[:2], expected)
            doc = telemetry(case)
            doc["per_slot"][slot]["timeouts"] = 2
            self.assertEqual(t.score(doc, case), t.score(telemetry(case), case))
            # A slow exit after the round is decided keeps the real score; it is only a warning.
            doc = telemetry(case)
            doc["per_slot"][slot]["end_status"] = "timeout"
            normal = t.score(telemetry(case), case)
            self.assertEqual(t.score(doc, case), normal)
            self.assertEqual(t.end_warnings(doc), [{"slot": slot, "end_status": "timeout"}])
        doc = telemetry(case)
        doc["scores"] = [0, 0, 1, 1]
        self.assertEqual(t.score(doc, case)[:2], ("normal", "loss"))
        doc["per_slot"].pop()
        self.assertEqual(t.score(doc, case)[:2], ("invalid", None))

    def test_fixed_pairs_complete_exposure_and_chat_only_control(self):
        for kind, count in [("full", 94), ("coverage", 36), ("teams", 40)]:
            cases = t.schedule(kind, 1, "v1", 123, chat="both")
            self.assertEqual(len(cases), count)
            job = dict(kind=kind, version="v1", versions={"v1": self.obj, "v0": self.obj}, cases=cases)
            rows = [sample(c) for c in cases]
            result = t.summarize(rows, job)
            self.assertTrue(result["ok"])
            if kind == "full":
                self.assertTrue(result["groups"]["4"]["same_version"])
                self.assertEqual(result["groups"]["3a"]["missing_by_seat"], [[], []])
            elif kind == "coverage":
                self.assertEqual(result["groups"]["9b"]["missing_by_seat"], [[], []])
            for i, c in enumerate(cases):
                cmd = t.command_for(self.binary, c, self.run, job["versions"], self.run/"x.json")
                self.assertNotIn("--timeout-ms", cmd)
                self.assertEqual("--no-team-chat" in cmd, kind == "teams" and i >= 20)
            rows[1]["detail"]["layout_id"] = "changed"
            self.assertFalse(t.summarize(rows, job)["ok"])

    def test_strict_first_death_no_death_and_passive_items(self):
        rows = [sample(c) for c in t.schedule("full", 1, "v1", 42)[:3]]
        for i, row in enumerate(rows):
            d = row["detail"]
            d["events"] = [{"tick": 75, "kind": "spawn", "item": "shield"},
                           {"tick": 76, "kind": "pick", "item": "shield", "seat": 0},
                           {"tick": 77, "kind": "absorb", "item": "shield", "seat": 0}]
            d["first_death"] = [75, 77, None][i]
        m = t.measurements(rows)
        self.assertEqual(m["coverage"]["spawn_before"], [1, 2])
        self.assertEqual(m["coverage"]["spawn_same_tick"], [1, 2])
        self.assertEqual(m["coverage"]["pick_no_death_to_end"], [1, 1])
        self.assertEqual(m["items"]["all"]["shield"]["absorb"], 3)
        self.assertEqual(m["items"]["candidate"]["shield"]["pick"], 2)
        self.assertIsNone(m["items"]["candidate"]["shield"]["use"])
        self.assertIsNone(m["items"]["all"]["shield"]["kill"])
        self.assertEqual(m["mean_spawns"], 1)

    def test_best_regression_warning_flags_weaker_version(self):
        (self.run / "002-full").mkdir(parents=True)
        (self.run / "003-full").mkdir(parents=True)
        t.save(self.run / "002-full" / "summary.json", {
            "groups": {
                "1": {"wins": 13, "losses": 1, "draws": 0},
                "2": {"wins": 10, "losses": 3, "draws": 1},
                "3a": {"wins": 12, "losses": 3, "draws": 3},
                "3b": {"wins": 11, "losses": 4, "draws": 3},
            }
        })
        t.save(self.run / "003-full" / "summary.json", {
            "groups": {
                "1": {"wins": 9, "losses": 4, "draws": 1},
                "2": {"wins": 11, "losses": 2, "draws": 1},
                "3a": {"wins": 11, "losses": 4, "draws": 3},
                "3b": {"wins": 10, "losses": 2, "draws": 6},
            }
        })
        state = {
            "jobs": [
                {"id": "002-full", "kind": "full", "version": "v1", "ok": True},
                {"id": "003-full", "kind": "full", "version": "v2", "ok": True},
            ]
        }
        job = {"id": "004-best", "kind": "best", "version": "v2", "previous": "v1"}
        res = {
            "groups": {
                "prev": {"opponent": "v1", "wins": 1, "losses": 5, "draws": 8, "valid": 14, "scheduled": 14,
                         "seconds": 1.0, "startup_ms": 100, "sides": [{"wins": 1, "losses": 2, "draws": 4},
                                                                      {"wins": 0, "losses": 3, "draws": 4}]}
            },
            "status": {"normal": 14},
            "pair_and_draw_errors": [],
        }
        warns = t.best_regression_warnings(self.run, state, job, res)
        self.assertEqual(len(warns), 2)
        self.assertIn("v1", warns[0])
        self.assertIn("71.9%", warns[1])
        res["regression_warnings"] = warns
        self.assertIn("退化警示", t.table(res))

    def test_luajit_snapshot_and_skip_same_prev(self):
        lua_src = Path(self.tmp.name) / "lua_bot"
        lua_src.mkdir()
        (lua_src / "starter_bot.lua").write_text("print('{}')\n", encoding="utf-8")
        obj = t.snapshot(self.run, lua_src, "luajit starter_bot.lua")
        self.assertEqual(obj["cmd"], "luajit starter_bot.lua")
        d = self.run / "same_prev"
        d.mkdir()
        state = t.init(d, "free", self.binary)
        state["versions"]["v0"] = obj
        job = t.start(d, state, "full", None, obj, t.DEFAULT_SEED, "classic")
        # Same object as v0 skips group 4 (14 games), leaving 80 games (64 1v1 + 16 mp).
        self.assertEqual(len(job["cases"]), 80)
        self.assertNotIn("4", {c["group"] for c in job["cases"]})


if __name__ == "__main__":
    unittest.main()
