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
    seats = [{"team": None if n == 2 else i//2,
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

    def test_plan_limits_prior_candidate_and_explicit_choice(self):
        for track, count in [("standard", 4), ("free", 7)]:
            d = self.run/track
            d.mkdir()
            state = t.init(d, track, self.binary)
            state["versions"]["v0"] = self.obj
            for num in range(1, count+1):
                job = t.start(d, state, "full", None, self.obj, t.DEFAULT_SEED, "classic")
                state = t.load(d/"training.json")
                self.assertEqual(state["full_count"], num)
                self.assertIsNone(state["best"])
                self.assertEqual(len(job["cases"]), 70)
                self.assertEqual(job["cases"][-1]["opponent"], "v"+str(num-1))
                self.assertEqual(job["cases"][28]["draw"], (num-1)*7)
                self.assertEqual(job["cases"][29]["draw"], (num-1)*7)
                with self.assertRaises(ValueError):
                    t.start(d, state, "full", None, self.obj, t.DEFAULT_SEED, "classic")
                state["active"] = None
            if track == "standard":
                with self.assertRaisesRegex(ValueError, "上限"):
                    t.start(d, state, "full", None, self.obj, t.DEFAULT_SEED, "classic")
                with self.assertRaises(ValueError):
                    t.init(d, "free", self.binary)
            job = t.start(d, state, "best", "v2", None, t.DEFAULT_SEED, "classic")
            self.assertEqual(state["best"], "v2")
            self.assertEqual(job["previous"], "v1")
            self.assertEqual(len(job["cases"]), 28)
            self.assertEqual(len(t.schedule("best", 2, "v1", 1)), 14)
            self.assertEqual(state["full_count"], count)

    def test_resume_keeps_failures_and_same_ticket(self):
        # Only run three rows; record both a failure and an interrupted attempt on disk.
        (self.run / "runs").mkdir()
        state = t.init(self.run/"runs", "standard", self.binary)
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
            for k, v in [("crashed_at", [1, 1]), ("invalid_replies", 1), ("timeouts", 1)]:
                doc = telemetry(case)
                doc["per_slot"][slot][k] = v
                expected = ("forfeit", "loss") if slot < 2 else ("invalid", None)
                self.assertEqual(t.score(doc, case)[:2], expected)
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
        for kind, count in [("full", 70), ("coverage", 36), ("teams", 40)]:
            cases = t.schedule(kind, 1, "v1", 123)
            self.assertEqual(len(cases), count)
            job = dict(kind=kind, version="v1", versions={"v1": self.obj, "v0": self.obj}, cases=cases)
            rows = [sample(c) for c in cases]
            result = t.summarize(rows, job)
            self.assertTrue(result["ok"])
            if kind == "full":
                self.assertTrue(result["groups"]["4"]["same_version"])
                self.assertEqual(len(result["groups"]["3a"]["missing_by_seat"][0]), 2)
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


if __name__ == "__main__":
    unittest.main()
