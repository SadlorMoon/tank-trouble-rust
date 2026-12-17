#!/usr/bin/env python3
"""Build a self-contained Windows x64 All-in-One portable Black-Box SDK bundle
(for GitHub Releases or offline distribution to clean machines with zero pre-installed runtimes).

Layout of the generated bundle:
  <out>/
    省钱档/               # Exact verified 38-file saver SDK + SHA256SUMS
    自由档/               # Exact verified 38-file free SDK + SHA256SUMS
    toolchains/           # Portable runtimes: python, node, w64devkit (gcc/g++), go, luajit
    进入便携环境.bat      # Double-click to open a shell with all portable toolchains on PATH
    env.ps1               # PowerShell dot-source helper: `. .\\env.ps1`
    看进度.bat            # Live overview watcher
    README.md             # Quick start for zero-install portable usage
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import urllib.request
import zipfile
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent
REPO_ROOT = TOOLS_DIR.parent
sys.path.insert(0, str(TOOLS_DIR))
import publish_sdk_blackbox as sdk  # noqa: E402

PYTHON_EMBED_URL = "https://www.python.org/ftp/python/3.12.10/python-3.12.10-embed-amd64.zip"
NODE_INDEX_URL = "https://nodejs.org/dist/index.json"
GO_DL_JSON_URL = "https://go.dev/dl/?mode=json"

PORTABLE_README = """# Tank Trouble (Pure-4399 v4.0) — All-in-One 便携免安装版（Windows x64）

本压缩包内置**黑盒 SDK（`省钱档/`、`自由档/`）**以及**免安装便携运行时（`toolchains/`）**，在一台完全干净的 Windows 电脑上**解压即用，无需安装任何软件或联网下载依赖**。

## 快速使用

1. 解压到非 `Desktop` 的本地普通目录（例如 `C:\\tank-sdk\\`）。
2. 双击 **`进入便携环境.bat`**（或在 PowerShell 中执行 `. .\\env.ps1`），将自动把本包内置的便携运行时加入当前窗口的 `PATH`（不修改系统环境变量、不写注册表）：
   - `python`（嵌入式 Python 3.12，零依赖直连 `sdk/tank_sim.dll`）
   - `node`（便携 Node.js，零 npm 依赖直连 `sdk/sim.wasm`）
   - `g++` / `gcc`（`w64devkit` MinGW-w64，配合 `templates/cpp/include/json.hpp` + `sdk/tank_sim.h`）
   - `go`（便携 Go，纯标准库零 cgo 直连 `sdk/tank_sim.dll`）
   - `luajit`（便携 LuaJIT 2.1，内置 FFI + `sdk/json.lua` 直连 `sdk/tank_sim.dll`）
   - 若本机已装 Rust（`cargo`），同样可直接构建 `templates/rust/`。
3. 把 `省钱档/` 或 `自由档/` 复制到新的工作目录即可开始开发或盲测；正式省钱档盲测前，先在新工作目录执行 `.\\bin\\tank_arena.exe budget` 立即开表（防止先离线开发再计时），双击 `看进度.bat` 可实时查看本机全部训练进度。
"""

ENTER_ENV_BAT = "\r\n".join([
    "@echo off",
    'set "SDK_ROOT=%~dp0"',
    'if "%SDK_ROOT:~-1%"=="\\" set "SDK_ROOT=%SDK_ROOT:~0,-1%"',
    'set "TC=%SDK_ROOT%\\toolchains"',
    'if exist "%TC%\\python" set "PATH=%TC%\\python;%PATH%"',
    'if exist "%TC%\\node" set "PATH=%TC%\\node;%PATH%"',
    'if exist "%TC%\\w64devkit\\bin" set "PATH=%TC%\\w64devkit\\bin;%PATH%"',
    'if exist "%TC%\\go\\bin" set "PATH=%TC%\\go\\bin;%PATH%"',
    'if exist "%TC%\\luajit" set "PATH=%TC%\\luajit;%PATH%"',
    'set "PYTHONIOENCODING=utf-8"',
    'set "GOROOT=%TC%\\go"',
    'set "GOCACHE=%SDK_ROOT%\\.gocache"',
    'set "GOPATH=%SDK_ROOT%\\.gopath"',
    "echo [Tank Trouble Portable SDK] Portable toolchains loaded into current shell:",
    "where python 2>nul && python --version",
    "where node 2>nul && node --version",
    "where g++ 2>nul && g++ --version | findstr /r \"g++\"",
    "where go 2>nul && go version",
    "where luajit 2>nul && luajit -v",
    "echo.",
    'cmd /k cd /d "%SDK_ROOT%"',
    "",
])

ENV_PS1 = """$script:SdkRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$script:Tc = Join-Path $script:SdkRoot "toolchains"
$prepend = @(
    (Join-Path $script:Tc "python"),
    (Join-Path $script:Tc "node"),
    (Join-Path $script:Tc "w64devkit\\bin"),
    (Join-Path $script:Tc "go\\bin"),
    (Join-Path $script:Tc "luajit")
) | Where-Object { Test-Path $_ }
if ($prepend.Count -gt 0) {
    $env:PATH = ($prepend -join ";") + ";" + $env:PATH
}
$env:PYTHONIOENCODING = "utf-8"
if (Test-Path (Join-Path $script:Tc "go")) {
    $env:GOROOT = Join-Path $script:Tc "go"
    $env:GOCACHE = Join-Path $script:SdkRoot ".gocache"
    $env:GOPATH = Join-Path $script:SdkRoot ".gopath"
}
Write-Host "[Tank Trouble Portable SDK] PATH updated for this PowerShell session." -ForegroundColor Green
"""


def _download(url: str, dst: Path) -> None:
    print(f"Downloading {url} -> {dst.name} ...", flush=True)
    req = urllib.request.Request(url, headers={"User-Agent": "tank-sdk-builder/1.0"})
    with urllib.request.urlopen(req, timeout=120) as resp, dst.open("wb") as f:
        shutil.copyfileobj(resp, f)


def ensure_portable_python(tc_dir: Path) -> Path | None:
    dst = tc_dir / "python"
    if (dst / "python.exe").is_file():
        return dst
    zpath = tc_dir / "_python_embed.zip"
    _download(PYTHON_EMBED_URL, zpath)
    dst.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(zpath) as zf:
        zf.extractall(dst)
    zpath.unlink(missing_ok=True)
    # Enable `import site` & current-dir imports in embeddable Python ._pth file
    for pth in dst.glob("python*._pth"):
        lines = pth.read_text(encoding="utf-8").splitlines()
        out = []
        for ln in lines:
            if ln.strip() == "#import site":
                out.append("import site")
            else:
                out.append(ln)
        if "." not in out:
            out.append(".")
        pth.write_text("\n".join(out) + "\n", encoding="utf-8")
    return dst


def ensure_portable_node(tc_dir: Path) -> Path | None:
    dst = tc_dir / "node"
    if (dst / "node.exe").is_file():
        return dst
    req = urllib.request.Request(NODE_INDEX_URL, headers={"User-Agent": "tank-sdk-builder/1.0"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        items = json.loads(resp.read().decode("utf-8"))
    lts = next((x for x in items if x.get("lts") and "win-x64-zip" in (x.get("files") or [])), None)
    if not lts:
        raise RuntimeError("failed to find Node.js LTS win-x64 zip")
    ver = lts["version"]
    url = f"https://nodejs.org/dist/{ver}/node-{ver}-win-x64.zip"
    zpath = tc_dir / f"node-{ver}-win-x64.zip"
    _download(url, zpath)
    tmp = tc_dir / "_node_extract"
    if tmp.exists():
        shutil.rmtree(tmp)
    with zipfile.ZipFile(zpath) as zf:
        zf.extractall(tmp)
    zpath.unlink(missing_ok=True)
    inner = next(tmp.iterdir())
    if dst.exists():
        shutil.rmtree(dst)
    inner.rename(dst)
    shutil.rmtree(tmp, ignore_errors=True)
    return dst


def copy_toolchains(tc_src: Path, tc_dst: Path, names: list[str]) -> list[str]:
    tc_dst.mkdir(parents=True, exist_ok=True)
    copied = []
    for name in names:
        src = tc_src / name
        if src.is_dir():
            print(f"Bundling toolchain: {name} ...", flush=True)
            shutil.copytree(src, tc_dst / name, dirs_exist_ok=True)
            copied.append(name)
        else:
            print(f"Skipping missing toolchain (not found in {tc_src}): {name}", flush=True)
    return copied


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out", required=True, type=Path, help="Output directory for the portable bundle")
    ap.add_argument("--toolchains-dir", type=Path, default=Path(r"C:\tank-runs\_toolchains"),
                    help="Local cache folder holding portable runtimes (python/node/w64devkit/go/luajit)")
    ap.add_argument("--arena", type=Path, help="Pre-built Laika-only tank_arena.exe (optional)")
    ap.add_argument("--tiers", nargs="+", choices=("saver", "free"), default=["saver", "free"],
                    help="Which SDK tiers to include (default: saver free)")
    ap.add_argument("--download-missing", action="store_true",
                    help="Auto-download portable Python embeddable & Node.js LTS if missing from --toolchains-dir")
    ap.add_argument("--zip", dest="zip_out", type=Path, help="Optional path to write a release .zip archive")
    args = ap.parse_args()

    out = args.out.resolve()
    if out.exists() and any(out.iterdir()):
        raise SystemExit(f"refusing nonempty --out: {out}")
    out.mkdir(parents=True, exist_ok=True)

    tc_src = args.toolchains_dir.resolve()
    tc_src.mkdir(parents=True, exist_ok=True)
    if args.download_missing:
        ensure_portable_python(tc_src)
        ensure_portable_node(tc_src)

    # 1. Assemble verified SDK tier folders
    sdk.write_branch_root(out)
    tier_names = {"saver": "省钱档", "free": "自由档"}
    for t in args.tiers:
        sdk.publish(REPO_ROOT, out / tier_names[t], platform="windows", arena=args.arena, tier=t)

    # 2. Bundle portable toolchains beside the verified SDK folders
    bundled = copy_toolchains(tc_src, out / "toolchains", ["python", "node", "w64devkit", "go", "luajit"])

    # 3. Write portable entry scripts & README
    (out / "README_便携版说明.md").write_text(PORTABLE_README.strip() + "\n", encoding="utf-8")
    (out / "进入便携环境.bat").write_bytes(ENTER_ENV_BAT.encode("ascii"))
    (out / "env.ps1").write_text(ENV_PS1, encoding="utf-8")

    print(f"Portable SDK bundle ready: {out} (toolchains: {', '.join(bundled) or 'none'})", flush=True)

    if args.zip_out:
        zout = args.zip_out.resolve()
        zout.parent.mkdir(parents=True, exist_ok=True)
        print(f"Creating release archive: {zout} ...", flush=True)
        with zipfile.ZipFile(zout, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as zf:
            for f in sorted(out.rglob("*")):
                if f.is_file():
                    zf.write(f, f.relative_to(out.parent))
        size_mb = zout.stat().st_size / (1024 * 1024)
        print(f"Archive created: {zout} ({size_mb:.1f} MB)", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
