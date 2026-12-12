"""Reproducible, out-of-package timing experiment; edits only a disposable source copy.

Requires the archive fixtures in docs/blind_tests, cargo and Node. Results are not a blind test.
Run after preparing sdk/sim.wasm. Never apply a control timing to the real checkout.
"""
from pathlib import Path
from collections import Counter
import argparse
import hashlib
import json
import os
import shutil
import statistics
import subprocess
import tempfile
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/benchmarks"))
from train_4399 import measurements

TIMES = (75, 100, 125)
ITEMS = "laser frag gatling homing remote death_ray mine shield el_toro".split()


def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


def coverage(rows):
    fallen = [r for r in rows if r["first_death"] is not None]
    none = [r for r in rows if r["first_death"] is None]
    out = dict(n=len(rows), deaths=len(fallen), no_death=len(none))
    out["first_death_median"] = statistics.median(r["first_death"] for r in fallen) if fallen else None
    out["mean_ticks"] = statistics.mean(r["ticks"] for r in rows) if rows else None
    for k in ("spawn", "pick"):
        for name, group, cmp in [("before", fallen, lambda t, d: t < d),
                                 ("same_tick", fallen, lambda t, d: t == d),
                                 ("no_death_to_end", none, lambda t, d: True)]:
            out[f"{k}_{name}"] = sum(any(e["kind"] == k and cmp(e["tick"], r["first_death"])
                                         for e in r["events"]) for r in group)
    counts = Counter((e["kind"], e["item"]) for r in rows for e in r["events"])
    counts.update(("grant", item) for r in rows for item in r["opening_items"])
    out["items"] = {it: {kind: counts[kind, it] for kind in ("spawn", "grant", "pick", "use", "absorb", "kill")}
                    for it in ITEMS}
    out["avg_spawn"] = sum(v["spawn"] for v in out["items"].values())/len(rows) if rows else None
    return out


def compare(out, tmp, rounds, seed):
    out.mkdir(parents=True, exist_ok=False)
    src = tmp / "source"
    src.mkdir()
    for x in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(ROOT / x, src)
    shutil.copytree(ROOT / "crates", src / "crates")
    mode = src / "crates/tank_core/src/mode.rs"
    original = mode.read_text(encoding="utf8")
    if "BRAWL_FIRST_TICK: u64 = 75;" not in original:
        raise ValueError("timing control no longer matches this revision")
    env = dict(os.environ, RUSTFLAGS="-D warnings")
    target = Path(env.get("CARGO_TARGET_DIR", str(ROOT / "target"))).resolve()
    env["CARGO_TARGET_DIR"] = str(target)
    bins = {}
    metadata = {"seed": seed, "rounds_per_side": rounds, "sim_sha256": sha(ROOT / "sdk/sim.wasm"),
                "node": subprocess.check_output(["node", "-v"], text=True).strip(), "binary_sha256": {}}
    for first in TIMES:
        mode.write_text(original.replace("BRAWL_FIRST_TICK: u64 = 75;", f"BRAWL_FIRST_TICK: u64 = {first};"), encoding="utf8")
        subprocess.run(["cargo", "build", "-p", "tank_arena", "--release", "--locked", "--no-default-features"],
                       check=True, cwd=src, env=env)
        bins[first] = tmp / f"arena_{first}"
        shutil.copy2(target / "release/tank_arena", bins[first])
        rules = subprocess.check_output([bins[first], "rules", "--json"])
        assert json.loads(rules)["modes"]["brawl"]["first_tick"] == first
        metadata["binary_sha256"][first] = sha(bins[first])
    manifest = {}
    for bot in ("laika", "archive1", "archive2"):
        work = tmp / bot
        (work / "docs").mkdir(parents=True)
        (work / "sdk").mkdir()
        command = "laika"
        if bot != "laika":
            for file in (ROOT / "docs" / "blind_tests" / f"第{bot[-1]}次").glob("*.js"):
                shutil.copy2(file, work)
                manifest[bot + "/" + file.name] = sha(file)
            for filename in ("sim.wasm","sim_client.js"):
                shutil.copy2(ROOT / "sdk" / filename, work / "sdk")
            command = "cmd:node bot.js"
        for name, first, flags in [("classic",75,["--mode","classic"]),
                                   *[(f"brawl_{t}",t,["--mode","brawl"]) for t in TIMES],
                                   ("same",75,["--mode","item","--item-mode","same"]),
                                   ("different",75,["--mode","item","--item-mode","different"])]:
            (work / "docs/rules.json").write_bytes(subprocess.check_output([bins[first],"rules","--json"]))
            for side in range(2):
                key = f"{bot}_{name}_slot{side}"
                raw = out / (key+".json")
                cmds = [command,"laika"][::1-2*side]
                args = [str(bins[first]), "--bot", cmds[0],"--bot",cmds[1], "--seed",str(seed),"--rounds",str(rounds),
                        *flags,"--telemetry", str(raw),"--json"]
                before=time.monotonic()
                ret=subprocess.run(args,cwd=work,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,timeout=240)
                elapsed=time.monotonic()-before
                path=out / (key+".run")
                path.write_text(json.dumps(dict(args=args[1:-2],seconds=elapsed,exit=ret.returncode,
                                                stderr=ret.stderr,stdout=ret.stdout),ensure_ascii=False),encoding="utf8")
                ret.check_returncode()
                report=json.loads(raw.read_bytes())
                assert report["thinking_budget"]=={"timeout_ms":25,"mode":"standard"}
                assert len(report["round_details"])==rounds
                print(key,round(elapsed,3),"timeouts",[x["timeouts"] for x in report["per_slot"]],flush=True)
    metadata["bot_sha256"] = manifest
    (out / "manifest.json").write_text(json.dumps(metadata,indent=2),encoding="utf8")
    summarize(out)


def summarize(out):
    summary={}
    for f in sorted(out.glob("*_slot0.json")):
        key=f.name.split("_slot")[0]
        reports=[json.loads((out / (key+f"_slot{s}.json")).read_bytes()) for s in (0,1)]
        rows=[r["round_details"] for r in reports]
        assert [(r["seed"],r["opening_items"],r["initial_checksum"],r["layout_id"]) for r in rows[0]] == [
                 (r["seed"],r["opening_items"],r["initial_checksum"],r["layout_id"]) for r in rows[1]]
        abnormalities = []
        for side,report in enumerate(reports):
            for s in report["per_slot"]:
                if s["timeouts"] or s["invalid_replies"] or s["crashed_at"] or s["end_status"] not in (None,"ok","exited"):
                    abnormalities.append([side, s["slot"],s["timeouts"],s["invalid_replies"],s["crashed_at"],s["end_status"],
                                          s["first_timeout_ticks"],s["first_invalid_reply_ticks"]])
        sample = [{"case": {"candidate_slots": [side]}, "detail": d}
                  for side, rounds in enumerate(rows) for d in rounds]
        healthy = [row for row in sample if not any(
            s["timeouts"] or s["invalid_replies"] or s["crashed_at"] is not None
            for s in row["detail"]["seats"])]
        summary[key] = {**coverage(rows[0]+rows[1]),"abnormal":abnormalities,
                        "all": measurements(sample), "normal": measurements(healthy)}
    (out/"summary.json").write_text(json.dumps(summary,indent=2),encoding="utf8")


if __name__=="__main__":
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out",required=True,type=Path)
    ap.add_argument("--rounds",default=12,type=int)
    ap.add_argument("--seed",default=13128001,type=int)
    par=ap.parse_args()
    with tempfile.TemporaryDirectory(prefix="mode-compare-") as tmp:
        compare(par.out.resolve(),Path(tmp),par.rounds,par.seed)
