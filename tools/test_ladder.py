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

    def rows(self):
        return ladder.results(self.dir, ladder.load_state(self.dir))

    def board(self, mode="classic"):
        return json.loads((self.dir / "leaderboard.json").read_text(encoding="utf-8"))["modes"][mode]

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
        rows = self.rows()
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
        pairs = [tuple(sorted(r["seats"])) for r in self.rows()[::2]]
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
        rows = self.rows()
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

    def test_cleanup_only_touches_own_games(self):
        """P1-01：别人放在 matches/ 下的东西、没打完的半局之外的文件都不能删。"""
        self.cli("init")
        self.bot("a", 6)
        notes = self.dir / "matches" / "我的笔记"
        notes.mkdir(parents=True)
        (notes / "a.txt").write_text("keep", encoding="utf-8")
        stray = self.dir / "matches" / "000001"  # a numbered folder the ladder never scheduled
        stray.mkdir()
        (stray / "x.ttrep").write_bytes(b"mine")
        code, out = self.run_ladder()  # only a + laika: plays
        self.assertEqual(code, 0, out)
        self.assertEqual((notes / "a.txt").read_text(encoding="utf-8"), "keep")
        self.assertEqual((stray / "x.ttrep").read_bytes(), b"mine")
        self.assertTrue(all(r["id"] != 1 for r in self.rows()))
        # Too few players must not clean anything either.
        shutil.rmtree(self.dir / "pool" / "a")
        self.run_ladder()
        self.assertTrue((notes / "a.txt").is_file() and (stray / "x.ttrep").is_file())

    def test_keep_replays_counts_own_games(self):
        """P1-01：keep_replays 只数天梯自己的对局，回放和遥测一起删，结果保留。"""
        self.cli("init")
        self.bot("a", 6)
        other = self.dir / "matches" / "999999"
        other.mkdir(parents=True)
        (other / "replay.ttrep").write_bytes(b"user")
        (other / "telemetry.json").write_text("{}", encoding="utf-8")
        for keep, expect in ((None, 2), (1, 1), (0, 0)):
            cfg = json.loads((self.dir / "ladder.json").read_text(encoding="utf-8"))
            cfg["keep_replays"] = keep
            (self.dir / "ladder.json").write_text(json.dumps(cfg), encoding="utf-8")
            self.run_ladder()
            newest = sorted(self.rows(), key=lambda r: -r["id"])
            kept = [r for r in newest if (self.dir / "matches" / f"{r['id']:06d}" / "replay.ttrep").exists()]
            self.assertEqual(len(kept), len(newest) if keep is None else keep)
            for r in newest:
                folder = self.dir / "matches" / f"{r['id']:06d}"
                self.assertEqual((folder / "replay.ttrep").exists(), (folder / "telemetry.json").exists())
                self.assertTrue((folder / "result.json").is_file())
            self.assertEqual((other / "replay.ttrep").read_bytes(), b"user")
            self.assertTrue((other / "telemetry.json").is_file())

    def test_interrupted_leg_is_replayed_with_same_seed(self):
        """P2-03：中断留下的半组，下次同种子同座位补打，凑成换边一对。"""
        self.cli("init")
        self.bot("a", 6)
        state = ladder.load_state(self.dir)
        ladder.scan(self.dir, state)
        games = [dict(fixture=1, mode="classic", seed=777, seats=["a@1", "laika"]),
                 dict(fixture=1, mode="classic", seed=777, seats=["laika", "a@1"])]
        state["next_fixture"] = 2
        ladder.assign_ids(self.dir, state, games)
        cfg = ladder.merged(ladder.DEFAULTS, {})
        ladder.play(self.dir, [str(self.arena)], games[0], state["versions"], cfg)
        half = self.dir / "matches" / f"{games[1]['id']:06d}"
        half.mkdir()
        (half / "telemetry.json").write_text("{", encoding="utf-8")  # killed mid-write
        ladder.save(self.dir / "state.json", state)
        code, out = self.run_ladder("--fixtures", "0")
        self.assertEqual(code, 0, out)
        rows = [r for r in self.rows() if r["seed"] == 777]
        self.assertEqual(sorted(tuple(r["seats"]) for r in rows), [("a@1", "laika"), ("laika", "a@1")])
        self.assertEqual(self.board()["summary"]["single_legs"], 0)

    def test_broken_bot_is_paused_then_restored(self):
        """P1-02：已入池的 bot 改坏了要暂停，不能拿旧版本继续打。"""
        self.cli("init")
        self.bot("a", 6)
        self.bot("b", 4)
        self.run_ladder()
        before = len(self.rows())
        (self.dir / "pool" / "b" / "bot.json").write_text("{bad json", encoding="utf-8")
        code, out = self.run_ladder()
        self.assertEqual(code, 1, out)
        self.assertIn("暂停", out)
        new = self.rows()[before:]
        self.assertTrue(new and all("b@1" not in r["seats"] for r in new))
        self.assertIn("b@1", (self.dir / "leaderboard.md").read_text(encoding="utf-8"))
        self.bot("b", 4)  # same content again: same version comes back
        code, out = self.run_ladder()
        self.assertEqual(code, 0, out)
        self.assertIn("恢复", out)
        self.assertTrue(any("b@1" in r["seats"] for r in self.rows()[before:]))
        self.assertNotIn("b@2", ladder.load_state(self.dir)["versions"])

    def test_new_version_shows_inherited_rating_before_playing(self):
        """P2-01：新版本还没打就上榜，显示继承分；人数不够也要刷新榜单。"""
        self.cli("init")
        self.bot("a", 9)
        self.run_ladder()
        old = next(x for x in self.board()["active"] if x["key"] == "a@1")["rating"]
        self.assertGreater(old, 1500)
        cfg = json.loads((self.dir / "ladder.json").read_text(encoding="utf-8"))
        cfg["anchor"]["enabled"] = False  # leaves a@2 alone: no games this run
        (self.dir / "ladder.json").write_text(json.dumps(cfg), encoding="utf-8")
        (self.dir / "pool" / "a" / "bot.py").write_text("print('v2')\n", encoding="utf-8")
        self.run_ladder()
        board = self.board()
        row = next(x for x in board["active"] if x["key"] == "a@2")
        prev = next(x for x in board["retired"] if x["key"] == "a@1")["rating"]
        self.assertEqual((row["games"], row["rating"]), (0, prev))

    def test_mixed_budgets_are_reported(self):
        """P2-02：表头按实际对局的思考时间写，混了要标出来。"""
        self.cli("init")
        self.bot("a", 6)
        self.run_ladder()
        md = (self.dir / "leaderboard.md").read_text(encoding="utf-8")
        self.assertNotIn("思考时间", md)
        cfg = json.loads((self.dir / "ladder.json").read_text(encoding="utf-8"))
        cfg["timeout_ms"] = 40
        (self.dir / "ladder.json").write_text(json.dumps(cfg), encoding="utf-8")
        self.run_ladder()
        cfg["timeout_ms"] = None
        (self.dir / "ladder.json").write_text(json.dumps(cfg), encoding="utf-8")
        self.cli("board")
        md = (self.dir / "leaderboard.md").read_text(encoding="utf-8")
        self.assertIn("25 ms × 2", md)
        self.assertIn("40 ms × 2", md)
        self.assertIn("混合", md)
        self.assertEqual(self.board()["summary"]["budgets_ms"], {"25": 2, "40": 2})

    def test_invalid_games_do_not_count_as_played(self):
        """P2-03：无效局不算打过，下次优先补这对。"""
        state = ladder.blank_state()
        state["versions"] = {k: {"active": True} for k in ("x@1", "y@1", "z@1")}
        cfg = ladder.merged(ladder.DEFAULTS, {"anchor": {"enabled": False, "rating": 1500}})
        history = [dict(id=1, mode="classic", seats=["x@1", "y@1"], status="error"),
                   dict(id=2, mode="classic", seats=["x@1", "z@1"], status="normal"),
                   dict(id=3, mode="classic", seats=["y@1", "z@1"], status="normal")]
        games = ladder.plan(state, cfg, history, 1, ladder.random.Random(0))
        self.assertEqual(sorted(games[0]["seats"]), ["x@1", "y@1"])

    @unittest.skipIf(sys.platform == "win32", "可执行位只在 POSIX 上有意义")
    def test_exec_bit_is_part_of_version(self):
        """P2-05：只改可执行位也要算新版本；直接执行的入口必须可执行。"""
        self.cli("init")
        folder = self.bot("a", 6, command="./run.sh")
        script = folder / "run.sh"
        script.write_text("#!/bin/sh\necho hi\n", encoding="utf-8")
        state = ladder.load_state(self.dir)
        report = ladder.scan(self.dir, state)
        self.assertEqual(report[0][1], "跳过")
        self.assertIn("可执行", report[0][2])
        script.chmod(0o755)
        self.assertEqual(ladder.scan(self.dir, state)[0][1], "新加入")
        (folder / "strength.txt").chmod(0o755)
        self.assertEqual(ladder.scan(self.dir, state)[0][1], "新版本")
        old = dict(state["versions"]["a@1"])
        old.pop("executable")
        old["id"] = ladder.identity(old["files"], old["cmd"])  # a version frozen before this fix
        self.assertEqual(ladder.version_id(old["files"], old["cmd"], None), old["id"])

    def test_board_on_python39(self):
        """P2-04：Python 3.9 下 init → run → board 都要能跑。"""
        py39 = shutil.which("python3.9")
        if not py39:
            self.skipTest("没有 python3.9")
        import subprocess
        self.bot("a", 6)
        script = Path(__file__).resolve().parent / "benchmarks" / "ladder.py"
        for args in (["init"], ["board"], ["run", "--arena", str(self.arena)], ["board"]):
            proc = subprocess.run([py39, str(script)] + args + ["--dir", str(self.dir)],
                                  capture_output=True, text=True, encoding="utf-8")
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("本机天梯排行", (self.dir / "leaderboard.md").read_text(encoding="utf-8"))

    def test_team_modes_expand_seats_and_rate_cleanly(self):
        """2v2 / 3v3 / 4v4 同门组队模式展开座位、传递 --teams 与 --spread-spawns 并独立计分。"""
        versions = {
            "a@1": {"cmd": "python bot.py"},
            "b@1": {"cmd": "node bot.js"},
        }
        cfg = ladder.merged(ladder.DEFAULTS, {"modes": ["2v2-classic", "3v3-brawl", "4v4-classic"]})
        for mode, k, expected_teams in [
            ("2v2-classic", 2, "0,0,1,1"),
            ("3v3-brawl", 3, "0,0,0,1,1,1"),
            ("4v4-classic", 4, "0,0,0,0,1,1,1,1"),
        ]:
            game = {"id": 1, "mode": mode, "seed": 42, "seats": ["a@1", "b@1"]}
            argv = ladder.arena_argv(["tank_arena"], game, self.dir, versions, cfg, self.dir / "t.json", self.dir / "r.ttrep")
            self.assertEqual(argv.count("--bot"), 2 * k)
            self.assertIn("--teams", argv)
            self.assertEqual(argv[argv.index("--teams") + 1], expected_teams)
            self.assertIn("--spread-spawns", argv)
            doc = {
                "seed": 42,
                "rounds": 1,
                "scores": [1] * k + [0] * k,
                "effective_rules": {"mode": "brawl" if "brawl" in mode else "classic", "item_mode": None},
                "thinking_budget": {"timeout_ms": 25},
            }
            ladder.check_telemetry(doc, game, cfg)

        # 同队多车同时超时判该队弃权负，不逃避为无效局；两队同时出错才判无效。
        same_team_faults = [{"slot": 4, "timeouts": 8}, {"slot": 6, "timeouts": 9}]
        self.assertEqual(ladder.resolve_team_outcome("invalid", same_team_faults, [0]*8, 4), ("forfeit", 0))
        both_teams_faults = [{"slot": 1, "timeouts": 8}, {"slot": 5, "timeouts": 9}]
        self.assertEqual(ladder.resolve_team_outcome("invalid", both_teams_faults, [0]*8, 4), ("invalid", None))


if __name__ == "__main__":
    unittest.main()
