"""Offline packaging regressions; the rules subprocess is stubbed, no git/network."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import subprocess

import publish_sdk_blackbox as sdk


class BlackboxPackageTests(unittest.TestCase):
    def setUp(self):
        self.tmp = TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name, "source")
        self.out = Path(self.tmp.name, "output")
        for name in (
            "target/release/tank_arena.exe",
            "sdk/tank_sim.dll", "sdk/tank_sim.h",
            "sdk/sim.wasm", "sdk/sim_client.py", "sdk/sim_client.js", "sdk/sim_client.rs",
            "sdk/sim_client.go", "sdk/sim_client.lua", "sdk/json.lua",
            "sdk/cpp/json.hpp",
            "docs/BOT_SDK_4399_指南.md",
            *(f"tools/benchmarks/{n}" for n in (
                "train_4399.py", "_common.py", "weapon_drills.py", "eval_4399_bot.py", "cricket_tournament.py",
            )),
        ):
            path = self.root / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(b"fixture\n")
        pe = bytearray(64)
        pe[:2] = b"MZ"
        pe[60:64] = (64).to_bytes(4, "little")
        (self.root / "target/release/tank_arena.exe").write_bytes(pe + b"PE\0\0\x64\x86")
        # The source tree has unrelated unlisted files; do not copy it wholesale.
        (self.root / "leftover.txt").write_bytes(b"not public")
        rules = patch.object(sdk.subprocess, "run",
                             return_value=subprocess.CompletedProcess([], 0, "{}"))
        rules.start()
        self.addCleanup(rules.stop)

    def test_linux_tiers_and_native_architecture(self):
        release = self.root / "target/release"
        elf = bytearray(64)
        elf[:7] = b"\x7fELF\x02\x01\x01"
        elf[16:20] = b"\x03\x00\x3e\x00"
        (release / "tank_arena").write_bytes(elf)
        (release / "libtank_sim_wasm.so").write_bytes(elf)
        (self.root / "sdk/sim_client_linux.go").write_text("// linux cgo\n", encoding="utf-8")
        for tier in sdk.TIERS:
            out = self.out / tier
            sdk.publish(self.root, out, platform="linux", tier=tier)
            sdk.verify(out)
            self.assertEqual(sdk.package_payload(out), sdk.LINUX_PAYLOAD | {sdk.BUDGET})
            self.assertIn("python3", (out / "templates/python/bot.json").read_text())
            self.assertIn("linux cgo", (out / "templates/go/sim_client.go").read_text())
            for lang in ("cpp", "go", "rust"):
                self.assertNotIn(".exe", (out / f"templates/{lang}/bot.json").read_text())
        for name in ("bin/tank_arena", "sdk/libtank_sim.so"):
            with self.subTest(name=name):
                path = out / name
                path.write_bytes(elf[:18] + b"\xb7\x00" + elf[20:])
                with self.assertRaisesRegex(ValueError, "Linux x86-64"):
                    sdk.check_binary(out, sdk.LINUX_PAYLOAD)
                path.write_bytes(elf)

    def test_release_path_remapping_handles_spaces_and_preserves_cross_flags(self):
        env=sdk.remapped_env(self.root, {"CARGO_HOME": str(self.root/"cargo home"), "RUSTFLAGS":"--test-flag"},
                             self.root/"rust sdk")
        flags=env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
        self.assertIn("--test-flag",flags)
        self.assertIn(f"--remap-path-prefix={self.root / 'cargo home'}=/cargo",flags)
        self.assertIn(f"--remap-path-prefix={self.root / 'rust sdk'}=/rust",flags)
        self.assertNotIn("RUSTFLAGS",env)

    def test_maintainer_document_counts_match_real_whitelist(self):
        repo = Path(__file__).resolve().parents[1]
        count = len(sdk.PAYLOAD)
        self.assertIn(f"{count} 文件白名单", (repo / "README.md").read_text(encoding="utf-8"))
        handoff = (repo / "docs/HANDOFF.md").read_text(encoding="utf-8")
        for phrase in [f"{count} 文件精确白名单", f"{count} 项精确白名单"]:
            self.assertIn(phrase, handoff)

    def test_exact_package_and_manifest(self):
        self.out.mkdir()  # Both new and existing empty destinations are supported.
        sdk.publish(self.root, self.out)
        self.assertEqual({p.relative_to(self.out).as_posix() for p in self.out.rglob("*")
                          if p.is_file()}, sdk.PAYLOAD | {"SHA256SUMS"})
        self.assertEqual(len((self.out / "SHA256SUMS").read_text().splitlines()), 37)
        self.assertIn("tools/train_4399.py", sdk.PAYLOAD)
        self.assertIn("sdk/tank_sim.dll", sdk.PAYLOAD)
        self.assertIn("sdk/tank_sim.h", sdk.PAYLOAD)
        self.assertIn("sdk/sim_client.rs", sdk.PAYLOAD)
        self.assertIn("sdk/sim_client.go", sdk.PAYLOAD)
        self.assertIn("sdk/sim_client.lua", sdk.PAYLOAD)
        self.assertIn("sdk/json.lua", sdk.PAYLOAD)
        self.assertIn("templates/node/starter_bot.js", sdk.PAYLOAD)
        self.assertIn("templates/python/bot.json", sdk.PAYLOAD)
        self.assertIn("templates/cpp/include/json.hpp", sdk.PAYLOAD)
        self.assertIn("templates/rust/src/sim_client.rs", sdk.PAYLOAD)
        self.assertIn("templates/go/main.go", sdk.PAYLOAD)
        self.assertIn("templates/luajit/starter_bot.lua", sdk.PAYLOAD)
        sdk.verify(self.out)
        # All text files in the black-box package must use canonical LF line endings so SHA256SUMS matches Git blobs.
        for rel in sdk.PAYLOAD:
            if not rel.endswith((".exe", ".dll", ".wasm")):
                self.assertNotIn(b"\r\n", (self.out / rel).read_bytes(), f"CRLF found in {rel}")
        (self.out / "sdk/sim.wasm").write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            sdk.verify(self.out)

    def test_tier_packages_differ_only_in_budget(self):
        saver, free = self.out.parent / "saver", self.out.parent / "free"
        sdk.publish(self.root, saver, tier="saver")
        sdk.publish(self.root, free, tier="free")
        sdk.publish(self.root, self.out)
        files = lambda d: {p.relative_to(d).as_posix() for p in d.rglob("*") if p.is_file()}
        self.assertEqual(files(saver), sdk.PAYLOAD | {"SHA256SUMS", "budget.json"})
        self.assertEqual(files(free), files(saver))
        self.assertNotIn("budget.json", files(self.out))
        self.assertEqual((saver / "budget.json").read_text(encoding="utf-8"), '{"tier":"saver","max_minutes":30,"max_parallel":4}\n')
        for name in sdk.PAYLOAD:
            self.assertEqual((saver / name).read_bytes(), (free / name).read_bytes(), name)
        readme = (saver / "README.md").read_text(encoding="utf-8")
        for label in ("94 局", "80 局", "`5b` 3v3", "`5c` 4v4", "`5d` 4 人混战"):
            self.assertIn(label, readme)
        sdk.verify(saver)
        sdk.verify(free)
        (free / "budget.json").write_text('{"tier":"saver","max_minutes":99999}\n', encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "budget.json"):
            sdk.verify(free)
        with self.assertRaisesRegex(ValueError, "tier"):
            sdk.publish(self.root, self.out.parent / "bad", tier="cheap")

    def test_branch_root_files_are_plain_and_the_bat_is_ascii(self):
        root = self.out.parent / "branch"
        sdk.write_branch_root(root)
        self.assertEqual({p.name for p in root.iterdir()}, set(sdk.BRANCH_FILES))
        bat = (root / "看进度.bat").read_bytes()
        bat.decode("ascii")
        self.assertTrue(bat.endswith(b"\r\n") and b"\n" not in bat.replace(b"\r\n", b""))
        self.assertIn(b"overview --watch --open", bat)
        readme = (root / "README.md").read_text(encoding="utf-8")
        self.assertIn("限时 30 分钟", readme)
        self.assertIn("看进度.bat", readme)

    def test_reject_non_windows_pe_binary(self):
        binary = self.root / "target/release/tank_arena"
        elf = bytearray(64)
        elf[:6] = b"\x7fELF\x02\x01"
        elf[18:20] = b"\x3e\0"
        binary.write_bytes(elf)
        with self.assertRaisesRegex(ValueError, "executable format"):
            sdk.publish(self.root, self.out.parent / "win", arena=binary)

    def test_public_tools_find_only_the_package_and_use_standard_budget(self):
        from importlib.util import spec_from_file_location, module_from_spec
        tools = Path(__file__).resolve().parent
        for name in ("train_4399.py", "_common.py", "eval_4399_bot.py", "weapon_drills.py", "cricket_tournament.py"):
            (self.root / "tools/benchmarks" / name).write_bytes((tools / "benchmarks" / name).read_bytes())
        sdk.publish(self.root, self.out)
        spec = spec_from_file_location("isolated_sdk_common", self.out / "tools/_common.py")
        public = module_from_spec(spec)
        spec.loader.exec_module(public)
        self.assertEqual(public.repo_root(), self.out)
        self.assertEqual(public.resolve_arena_cmd(None, public.repo_root()),
                         [str(self.out / "bin/tank_arena.exe")])
        import sys
        with subprocess.Popen([sys.executable, "-B", str(self.out / "tools/train_4399.py"), "--help"],
                              cwd=self.out, stdout=subprocess.PIPE, encoding="utf-8") as proc:
            help_text, _ = proc.communicate()
            self.assertEqual(proc.returncode, 0)
            self.assertIn("--resume", help_text)
        for name in ("eval_4399_bot.py", "weapon_drills.py", "cricket_tournament.py"):
            with subprocess.Popen([sys.executable, "-B", str(self.out / "tools" / name), "--help"],
                                  cwd=self.out, stdout=subprocess.PIPE, encoding="utf-8") as proc:
                help_text, _ = proc.communicate()
                self.assertEqual(proc.returncode, 0)
            self.assertIn("(default: arena)", " ".join(help_text.split()))

    def test_tampered_manifest_and_links_fail(self):
        sdk.publish(self.root, self.out)
        manifest = self.out / sdk.MANIFEST
        original = manifest.read_bytes()
        manifest.write_bytes(original.replace(b"  README.md", b"  WRONG", 1))
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            sdk.verify(self.out)
        manifest.write_bytes(original)
        linked = self.out / "sdk/sim.wasm"
        linked.unlink()
        try:
            linked.symlink_to(self.root / "sdk/sim.wasm")
        except OSError as exc:  # Windows may require Developer Mode for symlinks.
            self.skipTest(f"no symlink permission: {exc}")
        with self.assertRaisesRegex(ValueError, "links are not allowed"):
            sdk.verify(self.out)

    def test_nonempty_output_unchanged(self):
        self.out.mkdir()
        (self.out / "old.txt").write_bytes(b"keep")
        with self.assertRaisesRegex(ValueError, "nonempty"):
            sdk.publish(self.root, self.out)
        self.assertEqual(list(self.out.iterdir()), [self.out / "old.txt"])
        self.assertEqual((self.out / "old.txt").read_bytes(), b"keep")

    def test_failed_assembly_leaves_no_partial_output(self):
        (self.root / "sdk/sim_client.py").unlink()
        with self.assertRaises(FileNotFoundError):
            sdk.publish(self.root, self.out)
        self.assertFalse(self.out.exists())
        self.assertFalse(list(self.out.parent.glob(".sdk-stage-*")))

    def test_missing_extra_or_unlisted_empty_directory_fails(self):
        sdk.publish(self.root, self.out)
        extra = self.out / "foreign"
        extra.mkdir()
        with self.assertRaisesRegex(ValueError, "unexpected SDK path"):
            sdk.verify(self.out)
        extra.rmdir()
        extra.write_bytes(b"fixture")
        with self.assertRaisesRegex(ValueError, "unexpected SDK path"):
            sdk.verify(self.out)
        extra.unlink()
        (self.out / ".gitignore").unlink()
        with self.assertRaisesRegex(ValueError, "missing SDK files"):
            sdk.verify(self.out)


if __name__ == "__main__":
    unittest.main()
