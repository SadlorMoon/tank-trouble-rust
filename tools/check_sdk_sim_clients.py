"""Release gate, not part of the blind package: run from any cwd with a standalone SDK directory.

Uses Node's built-in WebAssembly and Python wasmtime. Executes the guide examples exactly;
compares all nine wrapper operations on shipped bytes and an engine-generated observation.
"""
import argparse
import json
import math
import re
import subprocess
import sys
from pathlib import Path


def run(exe, flag, program, root, inp=None):
    return subprocess.run([exe, flag, program], cwd=root, text=True, input=inp,
                          encoding="utf-8", capture_output=True, check=True).stdout


def main(root):
    guide = (root / "docs/BOT_SDK_4399.md").read_text(encoding="utf-8")
    examples = guide.split("### 模拟器最小示例", 1)[1]
    expected = float(re.search(r"\| 0° \| 前 \| 1 \| [^|]+ \| ([\d.]+) \|", guide)[1])
    for lang, exe, flag in [("python", sys.executable, "-c"), ("js", "node", "-e")]:
        program = re.search(r"```" + lang + r"\n(.*?)\n```", examples, re.S)[1]
        assert math.isclose(float(run(exe, flag, program, root)), expected, abs_tol=1e-8)
    obs = json.loads(guide.split("```json\n", 1)[1].split("```", 1)[0])
    # Deliberately wrong hints: dimensions reconstruct the geometry; hints don't override it.
    correct = json.dumps(obs, ensure_ascii=False)
    obs["maze"].update(scale=1, wall_thickness=1)
    obs["extra"] = "测试" * 20000  # exercise UTF-8 and a fresh memory view
    source = json.dumps(obs, ensure_ascii=False)
    py = """
from sdk.sim_client import SimClient
import sys,json
s=SimClient("sdk/sim.wasm")
raw=sys.stdin.buffer.read()
out=[s.rules(), s.load_obs(raw), s.state(), s.save_slot(0), s.step([33,0]), s.step_n([8,0],3),
     s.restore_slot(0), s.state(), s.trace_bullet(192,156,0,-11.52,0,20), s.restore_slot(100)]
out.append(s.probe([[[16,16]]*40, [[1,0]]*40, [[0,0]]*40], 0)); out.append(s.state())
try: s.load_obs("{}")
except ValueError: out.append(True)
print(json.dumps(out))
"""
    js = """
const { SimClient }=require('./sdk/sim_client.js'), s=new SimClient();
const raw=require('node:fs').readFileSync(0);
const out=[s.rules(),s.load_obs(raw),s.state(),s.save_slot(0),s.step([33,0]),s.step_n([8,0],3),
           s.restore_slot(0),s.state(),s.trace_bullet(192,156,0,-11.52,0,20),s.restore_slot(100)];
out.push(s.probe([Array(40).fill([16,16]), Array(40).fill([1,0]), Array(40).fill([0,0])], 0), s.state());
try { s.load_obs('{}'); } catch { out.push(true); } console.log(JSON.stringify(out));
"""
    # Consume the bounds actually shipped in the guide, not arbitrary smoke slot numbers.
    first, end = (int(n) for n in re.search(r"sim_save_slot\(slot: (\d+)\.\.(\d+)\)", guide).groups())
    assert first == 0 and first < end
    py = py.replace("save_slot(0)", f"save_slot({end - 1})").replace("restore_slot(0)", f"restore_slot({end - 1})").replace("restore_slot(100)", f"restore_slot({end})")
    js = js.replace("save_slot(0)", f"save_slot({end - 1})").replace("restore_slot(0)", f"restore_slot({end - 1})").replace("restore_slot(100)", f"restore_slot({end})")
    left = json.loads(run(sys.executable, "-c", py, root, source))
    right = json.loads(run("node", "-e", js, root, source))
    reference = json.loads(run("node", "-e", js, root, correct))
    assert right == reference, "observed scale hints changed canonical geometry"
    assert left == right and left[0] == json.loads((root / "docs/rules.json").read_bytes())
    assert left[3] is True and left[6] is True and left[2] == left[7]
    assert left[9] is False and left[12] is True and left[4]["tick"] == left[2]["tick"] + 1
    # sim_probe: one result per plan, ticks stop at the hit, and the loaded state is untouched.
    assert len(left[10]) == 3 and left[11] == left[7]
    assert all(r["ticks"] == (r["hit_tick"] or 40) for r in left[10])
    assert left[5]["tick"] == left[4]["tick"] + 3
    # A single remaining live tick must freeze before the next attempted turn.
    late = json.loads(correct)
    late.update(phase="aftermath", phase_ticks_left=1)
    late["tanks"][1]["alive"] = False
    raw = json.dumps(late)
    left = json.loads(run(sys.executable, "-c", py, root, raw))
    right = json.loads(run("node", "-e", js, root, raw))
    assert left == right and left[2]["phase_ticks_left"] == 1
    assert left[4]["phase"] == "frozen"
    assert left[4]["tanks"][0]["angle"] == left[5]["tanks"][0]["angle"]
    print("Python + Node: packaged examples, all wrapper operations and phase boundary agree")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    main(parser.parse_args().package.resolve())
