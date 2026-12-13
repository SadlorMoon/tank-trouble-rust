"""T5 本机天梯：扫描、排赛、积分和整轮运行。用假竞技场，不跑真对局。"""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import shutil
import stat
import sys
import tempfile
import textwrap
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent / "benchmarks"))
import ladder

# Strength per seat: laika 5, a command bot reads strength.txt; -1 crashes. Higher wins.
FAKE_ARENA = textwrap.dedent('''\
    #!/usr/bin/env python3
    import json, sys
    from pathlib import Path
    a = sys.argv[1:]
    get = lambda f: a[a.index(f) + 1]
    bots = [a[i + 1] for i, x in enumerate(a) if x == "--bot"]
    dirs = dict(a[i + 1].split(":", 1) for i, x in enumerate(a) if x == "--bot-dir")
    power = [5 if b == "laika" else int((Path(dirs[str(i)]) / "strength.txt").read_text())
             for i, b in enumerate(bots)]
    rows = [dict(slot=i, invalid_replies=0, timeouts=0, crashed_at=[1, 0] if p < 0 else None,
                 end_status="ok") for i, p in enumerate(power)]
    scores = [int(power[0] > power[1]), int(power[1] > power[0])]
    mode = get("--mode")
    item = get("--item-mode") if "--item-mode" in a else None
    budget = int(get("--timeout-ms")) if "--timeout-ms" in a else 25
    Path(get("--replay")).write_bytes(b"TTREP")
    Path(get("--telemetry")).write_text(json.dumps(dict(
        seed=int(get("--seed")), rounds=1, scores=scores, per_slot=rows, total_ticks=100,
        thinking_budget={"timeout_ms": budget, "mode": "standard"},
        effective_rules={"mode": mode, "item_mode": item})))
''')


@unittest.skipIf(sys.platform == "win32", "假竞技场靠 shebang 启动")
class Ladder(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.dir = self.root / "ladder"
        self.arena = self.root / "fake_arena.py"
        self.arena.write_text(FAKE_ARENA, encoding="utf-8")
        self.arena.chmod(self.arena.stat().st_mode | stat.S_IXUSR)

    def tearDown(self):
        self.tmp.cleanup()

    def bot(self, name, strength, command=None, **extra):
        folder = self.dir / "pool" / name
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "bot.py").write_text("print('hi')\n", encoding="utf-8")
        (folder / "strength.txt").write_text(str(strength), encoding="utf-8")
        info = dict(name=name.title(), author="Tester", version="1",
                    command=command if command is not None else [sys.executable, "bot.py"], **extra)
        (folder / "bot.json").write_text(json.dumps(info), encoding="utf-8")
        return folder

    def cli(self, *args):
        buf = StringIO()
        with redirect_stdout(buf):
            code = ladder.main(list(args) + ["--dir", str(self.dir)])
        return code, buf.getvalue()

    def run_ladder(self, *extra):
        return self.cli("run", "--arena", str(self.arena), "--rng-seed", "1", *extra)

    def test_scan_versions_and_rejections(self):
        self.cli("init")
        self.bot("alpha", 6)
        self.bot("nocmd", 1, command="")
        self.bot("escape", 1, command=["python", "../bot.py"])
        self.bot("missing", 1, command="node main.js")
        state = ladder.blank_state()
        report = {name: what for name, what, _ in ladder.scan(self.dir, state)}
        self.assertEqual(report, {"alpha": "新加入", "escape": "跳过", "missing": "跳过", "nocmd": "跳过"})
        self.assertEqual({what for _, what, _ in ladder.scan(self.dir, state)}, {"跳过"})
        (self.dir / "pool" / "alpha" / "bot.py").write_text("print('v2')\n", encoding="utf-8")
        self.assertEqual(ladder.scan(self.dir, state)[0][1], "新版本")
        self.assertFalse(state["versions"]["alpha@1"]["active"])
        self.assertEqual(state["versions"]["alpha@2"]["previous"], "alpha@1")
        for name in ("alpha", "nocmd", "escape", "missing"):
            shutil.rmtree(self.dir / "pool" / name)
        self.assertEqual(ladder.scan(self.dir, state)[0][1], "退出")
        self.assertFalse(state["versions"]["alpha@2"]["active"])

    def test_full_run_rates_and_keeps_replays(self):
        self.cli("init")
        self.bot("strong", 9)
        self.bot("weak", 1)
        self.bot("crashy", -1)
        code, out = self.run_ladder()
        self.assertEqual(code, 0, out)
        rows = ladder.results(self.dir)
        self.assertEqual(len(rows), 12)  # 4 players -> 6 pairs, both sides
        for pair in zip(rows[::2], rows[1::2]):
            self.assertEqual(pair[0]["seed"], pair[1]["seed"])
            self.assertEqual(pair[0]["seats"], pair[1]["seats"][::-1])
        self.assertTrue(all((self.dir / "matches" / f"{r['id']:06d}" / "replay.ttrep").is_file() for r in rows))
        board = json.loads((self.dir / "leaderboard.json").read_text(encoding="utf-8"))
        order = [x["key"] for x in board["modes"]["classic"]["active"]]
        self.assertEqual(order, ["strong@1", "laika", "weak@1", "crashy@1"])
        laika = board["modes"]["classic"]["active"][1]
        self.assertEqual(laika["rating"], 1500)  # anchor stays fixed
        crashy = board["modes"]["classic"]["active"][3]
        self.assertEqual((crashy["losses"], crashy["forfeit_losses"]), (6, 6))
        self.assertIn("本机天梯排行", (self.dir / "leaderboard.md").read_text(encoding="utf-8"))

    def test_limit_picks_least_played_pairs(self):
        self.cli("init")
        self.bot("a", 6)
        self.bot("b", 4)
        self.run_ladder("--fixtures", "1")
        self.run_ladder("--fixtures", "1")
        self.run_ladder("--fixtures", "1")
        pairs = [tuple(sorted(r["seats"])) for r in ladder.results(self.dir)[::2]]
        self.assertEqual(len(set(pairs)), 3)

    def test_settings_modes_budget_and_invalid_games(self):
        self.cli("init")
        cfg = json.loads((self.dir / "ladder.json").read_text(encoding="utf-8"))
        cfg.update(modes=["brawl", "item-different"], timeout_ms=40, anchor={"enabled": False, "rating": 1500})
        (self.dir / "ladder.json").write_text(json.dumps(cfg), encoding="utf-8")
        self.bot("a", 6)
        self.bot("b", 4)
        code, out = self.run_ladder()
        self.assertEqual(code, 0, out)
        rows = ladder.results(self.dir)
        self.assertEqual(sorted({r["mode"] for r in rows}), ["brawl", "item-different"])
        self.assertTrue(all(r["budget_ms"] == 40 and r["status"] == "normal" for r in rows))
        self.assertIn("40 ms", (self.dir / "leaderboard.md").read_text(encoding="utf-8"))
        cfg["bogus"] = 1
        (self.dir / "ladder.json").write_text(json.dumps(cfg), encoding="utf-8")
        self.assertEqual(self.cli("board")[0], 2)

    def test_ratings_inherit_reset_and_invalid(self):
        state = ladder.blank_state()
        state["versions"] = {
            "x@1": {"active": False, "previous": None},
            "x@2": {"active": True, "previous": "x@1"},
            "y@1": {"active": True, "previous": None},
        }
        game = lambda i, seats, winner, status="normal": dict(
            id=i, mode="classic", seats=seats, winner=winner, status=status, end_warnings=[])
        history = [game(1, ["x@1", "y@1"], 0), game(2, ["y@1", "x@1"], 1),
                   game(3, ["x@2", "y@1"], None), game(4, ["x@2", "y@1"], None, "error")]
        cfg = ladder.merged(ladder.DEFAULTS, {})
        board = ladder.ratings(state, cfg, history)["classic"]
        x1 = board["x@1"]["rating"]
        self.assertGreater(x1, 1500)
        self.assertLess(board["x@2"]["rating"], x1)  # inherited, then drew a weaker side
        self.assertEqual(board["x@2"]["invalid"], 1)
        self.assertEqual(board["x@2"]["games"], 1)
        reset = ladder.ratings(state, ladder.merged(ladder.DEFAULTS, {"new_version": "reset"}), history)
        self.assertGreater(board["x@2"]["rating"], 1500)
        self.assertLess(reset["classic"]["x@2"]["rating"], 1500)  # restarted at 1500, drew a weaker side
        self.assertGreater(reset["classic"]["x@2"]["rating"], reset["classic"]["y@1"]["rating"])


if __name__ == "__main__":
    unittest.main()
