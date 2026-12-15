"""One-command retest (T23 section 8): game plan, text counting and the report, without an arena."""
import json
from pathlib import Path
import random
import subprocess
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import retest_4399 as r


PAST = [(name, Path(name), "node bot.js") for name in ("第2次", "第4次 DSH", "第4次 Ember")]


class PlanTests(unittest.TestCase):
    def test_full_plan_matches_the_documented_counts(self):
        games = r.plan(1.0, random.Random(7), set(r.SECTIONS), PAST)
        count = lambda label: sum(g["label"] == label for g in games)
        self.assertEqual((count("经典"), count("乱斗")), (50, 50))
        self.assertEqual((count("道具·相同"), count("道具·不同")), (18, 18))
        for label in ("2v2", "2v2·关队聊", "3v3", "4v4", "4v4·关队聊", "2v2v2v2", "混编"):
            self.assertEqual(count(label), 20, label)
        self.assertEqual(count("2v2v2"), 21, "7 seeds x 3 rotations")
        self.assertEqual((count("4 人混战"), count("8 人混战")), (20, 20))
        for name, _, _ in PAST:
            self.assertEqual(count("对" + name), 50)
        self.assertEqual(len(games), 487)

    def test_each_seat_gets_all_nine_items_and_chat_off_reuses_seeds(self):
        games = r.plan(1.0, random.Random(3), {"items", "teams"}, [])
        for mode in ("same", "different"):
            items = [g for g in games if g.get("item_mode") == mode]
            self.assertEqual(sorted({g["item_index"] for g in items}), list(range(9)))
            self.assertEqual(len({g["item_seed"] for g in items}), 1)
        for label in r.CHAT_OFF:
            on = [g["seed"] for g in games if g["label"] == label]
            off = [g["seed"] for g in games if g["label"] == label + "·关队聊"]
            self.assertEqual(on, off)

    def test_teams_rotate_so_the_candidate_sits_on_every_side(self):
        games = [g for g in r.plan(1.0, random.Random(5), {"teams"}, []) if g["label"] == "2v2v2"]
        first = games[:3]
        self.assertEqual({tuple(i for i, s in enumerate(g["seats"]) if s == "me") for g in first},
                         {(0, 1), (2, 3), (4, 5)})
        for g in games:
            mine = {g["teams"][i] for i, s in enumerate(g["seats"]) if s == "me"}
            self.assertEqual(len(mine), 1, "the candidate seats form one team")

    def test_scale_keeps_at_least_one_game_per_item(self):
        games = r.plan(0.01, random.Random(1), set(r.SECTIONS), [])
        self.assertTrue(all(sum(g["label"] == label for g in games) >= 1
                            for label in ("经典", "道具·相同", "2v2v2v2", "8 人混战")))


class TextTests(unittest.TestCase):
    def test_a_thought_counts_once_per_change_of_each_seat_and_every_say_counts(self):
        frames = [
            {"type": "tick", "thought": [{"slot": 0, "text": "找入口"}, {"slot": 1, "text": "找入口"}],
             "say": [{"slot": 0, "text": "A 1"}]},
            {"type": "tick", "thought": [{"slot": 0, "text": "找入口"}, {"slot": 2, "text": "Laika"}],
             "say": [{"slot": 0, "text": "A 1"}, {"slot": 2, "text": "x"}]},
            {"type": "tick", "thought": [{"slot": 1, "text": "躲弹"}]},
            {"type": "meta"},
        ]
        out = "\n".join(json.dumps(f, ensure_ascii=False) for f in frames).encode("utf-8")
        with patch.object(r.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, out, b"")):
            thoughts, says = r.texts(Path("arena"), Path("x.ttrep"), [0, 1])
        self.assertEqual(thoughts, [[0, "找入口"], [1, "找入口"], [1, "躲弹"]])
        self.assertEqual(says, [[0, "A 1"], [0, "A 1"]])


def row(label, result, **extra):
    base = dict(label=label, seed=1, status="normal", result=result, faults=[], candidate_slots=[0, 1],
                teams=[0, 0, 1, 1], chat=True, max_latency_ms=3.0, timeouts=0, late_replies=[],
                thoughts=[[0, "找入口"], [1, "找入口"], [0, "躲弹"]], says=[[0, "P2 1 2"], [1, "P2 3 4"]],
                say_delivered=2)
    base.update(extra)
    return base


class ReportTests(unittest.TestCase):
    def test_report_counts_per_seat_and_groups_says_by_first_word(self):
        rows = [row("2v2", "win"), row("2v2", "loss"), row("2v2·关队聊", "draw", chat=False, says=[]),
                dict(label="经典", seed=1, status="error", result=None, faults=[{"error": "boom"}], seconds=0.1)]
        text = r.report(rows, dict(name="t", bot="b", cmd="c", seed=9, arena="a", minutes=1.0))
        self.assertIn("| 2v2 | 2 | 1–1–0 | 50.0% | 0 |", text)
        self.assertIn("| 2v2 | 1–1–0（50.0%） | 0–0–1（0.0%） |", text)
        self.assertIn("每个 bot 座位每局平均换 1.5 次想法", text)
        self.assertIn("平均发 1.0 条", text)
        self.assertIn("人次", text)
        self.assertIn("“P2” 4 次", text)
        self.assertIn("第 4 局 经典 种子 1：boom", text)

    def test_consecutive_timeouts_of_one_seat_count_as_one_stall(self):
        rows = [row("8 人混战", "loss", timeouts=6,
                    late_replies=[[3, 167, 148.6], [3, 168, 123.7], [3, 169, 98.7], [3, 300, 30.0], [4, 301, None]]),
                row("经典", "win", timeouts=1, late_replies=[[0, 0, 50.0]])]
        stalls, waited = r.stall_runs(rows)
        self.assertEqual(len(stalls), 4)
        self.assertEqual(sorted(waited), [30.0, 50.0, 148.6])
        text = r.report(rows, dict(name="t", bot="b", cmd="c", seed=9, arena="a", minutes=1.0))
        self.assertIn("bot 一共超时 7 次，来自 4 次卡顿", text)
        self.assertIn("最快 30.0 ms、最慢 148.6 ms", text)


if __name__ == "__main__":
    unittest.main()
