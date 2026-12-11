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
            "target/release/tank_arena.exe", "sdk/sim.wasm", "sdk/sim_client.py",
            "docs/BOT_SDK_4399_指南.md", "mods/_templates/bot_template/bot.py",
            "crates/tank_arena/examples/starter_rust_bot.rs",
            *(f"tools/benchmarks/{n}" for n in (
                "_common.py", "weapon_drills.py", "eval_4399_bot.py", "cricket_tournament.py",
            )),
        ):
            path = self.root / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(b"fixture\n")
        # The source tree has unrelated unlisted files; do not copy it wholesale.
        (self.root / "leftover.txt").write_bytes(b"not public")
        rules = patch.object(sdk.subprocess, "run",
                             return_value=subprocess.CompletedProcess([], 0, "{}"))
        rules.start()
        self.addCleanup(rules.stop)

    def test_exact_package_and_manifest(self):
        self.out.mkdir()  # Both new and existing empty destinations are supported.
        sdk.publish(self.root, self.out)
        self.assertEqual({p.relative_to(self.out).as_posix() for p in self.out.rglob("*")
                          if p.is_file()}, sdk.PAYLOAD | {"SHA256SUMS"})
        self.assertEqual(len((self.out / "SHA256SUMS").read_text().splitlines()), 16)
        sdk.verify(self.out)
        (self.out / "sdk/sim.wasm").write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            sdk.verify(self.out)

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
