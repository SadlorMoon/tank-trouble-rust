"""Prepare an independent repeat of T1-3 with the original Windows SDK ZIP."""
import argparse
import hashlib
import json
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def digest(data):
    return hashlib.sha256(data).hexdigest()


def check(ok, value):
    if not ok:
        raise SystemExit(f"校验失败 {value}")


def materialize(dst, data, expected):
    if digest(data) != expected:
        data = data.replace(b"\r\n", b"\n")
    check(digest(data) == expected, dst.name)
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", type=Path, required=True, help="对应的原版 Windows 发行 ZIP")
    parser.add_argument("--out", type=Path, required=True, help="新建的输出目录")
    parser.add_argument("--prepare-only", action="store_true", help="只检查和准备，跳过对局")
    args = parser.parse_args()
    manifest = json.loads((ROOT / "frozen.json").read_bytes())
    plan = json.loads((ROOT / "plan.json").read_bytes())
    check(digest((ROOT / "plan.json").read_bytes()) ==
          "987a31fc17c6be2878141f3d092bec1d7de7b6d8f70affff47a437714125f350", "计划文件")
    print("SDK 压缩包与原包相同" if digest(args.sdk.read_bytes()) == plan["sdk_sha256"]
          else "ZIP 封装有差异，逐文件验证冻结清单")
    check(shutil.which("python") and shutil.which("node"), "python / node")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    work = out / "independent"
    work.mkdir()
    shutil.copy2(ROOT / "plan.json", out / "plan.json")
    for name in ("holdout.py", "frozen.json"):
        shutil.copy2(ROOT / name, work / name)
    with zipfile.ZipFile(args.sdk) as archive:
        names = [item.filename for item in archive.infolist() if not item.is_dir()]
        check(bool(names), "SDK 文件清单")
        prefix = "" if "README.md" in names else names[0].partition("/")[0] + "/"
        check(sorted(names) == sorted(prefix + n for n in manifest["package"]), "SDK 文件清单")
        for name, expected in manifest["package"].items():
            data = archive.read(prefix + name)
            check(digest(data) == expected, name)
            materialize(work / "package" / name, data, expected)
    for name, expected in manifest["candidate"]["files"].items():
        materialize(work / "candidate" / name, (ROOT / "bot" / name).read_bytes(), expected)
    for name, expected in manifest["previous"]["files"].items():
        source = ROOT.parent / "第2次" / name if name == "bot.js" else work / "package" / name
        materialize(work / "previous" / name, source.read_bytes(), expected)
    print("复测目录已就绪", work, flush=True)
    if not args.prepare_only:
        subprocess.run([sys.executable, "-B", "-u", "holdout.py"], cwd=work, check=True)


if __name__ == "__main__":
    main()
