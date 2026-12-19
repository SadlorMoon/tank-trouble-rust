#!/usr/bin/env python3
"""从仓库重建评测环境（容器被回收后用）：编译竞技场与模拟库，搭出 pool/，编译 C++/Rust 的 Bot。
用法：python3 setup_pool.py <工作目录>   （工作目录里要有 pool_info.json，脚本会写入 pool/ 与 lib/）"""
import os, sys, json, shutil, re, subprocess
W = os.path.abspath(sys.argv[1]); os.makedirs(W, exist_ok=True)
R = '/home/user/tank-trouble-rust'
sh = lambda c, **k: subprocess.run(c, shell=True, **k)
sh(f'cd {R} && cargo build --release -p tank_arena --locked && cargo build --release -p tank_sim_wasm --locked')
os.makedirs(W + '/lib', exist_ok=True)
shutil.copy(R + '/target/release/libtank_sim_wasm.so', W + '/lib/libtank_sim.so')
pool = W + '/pool'; shutil.rmtree(pool, ignore_errors=True); os.makedirs(pool)
os.chdir(R + '/docs/blind_tests')
info = {}
for root, ds, fs in sorted(os.walk('.')):
    if os.path.basename(root) == 'bot' and 'bot.json' in fs and '/versions/' not in root:
        parts = root.split('/'); g = [p for p in parts if '__' in p][0]
        rnd = re.sub(r'[^0-9]', '', parts[1]) or 'B'
        i = len([k for k in info if k.startswith('b' + rnd + '_')]) + 1
        nm = f'b{rnd}_{i:02d}'
        if nm == 'b5_04': info[nm] = 1; continue   # NeonTank 在 Linux 编译不过，跳过（占位保持编号）
        shutil.copytree(root, pool + '/' + nm); info[nm] = 1
info.pop('b5_04', None)
for d in os.listdir(pool):
    for dp, _, fs in os.walk(f'{pool}/{d}'):
        if 'sim_client.py' in fs or 'sim_client.js' in fs:
            shutil.copy(W + '/lib/libtank_sim.so', dp); shutil.copy(R + '/sdk/sim.wasm', dp)
for d in os.listdir(pool):
    p = f'{pool}/{d}'; cmd = json.load(open(p + '/bot.json'))['command'][0]
    cpp = [f for f in os.listdir(p) if f.endswith('.cpp')]
    if cpp:
        shutil.copy(R + '/sdk/tank_sim.h', p); shutil.copy(R + '/sdk/cpp/json.hpp', p)
        sh(f'cd {p} && g++ -std=gnu++17 -O2 -I. {cpp[0]} -o bot.exe -L{W}/lib -ltank_sim -Wl,-rpath,{W}/lib')
    elif os.path.exists(p + '/Cargo.toml'):
        sh(f'cd {p} && cargo build --release && cp target/release/bot_v1 bot.exe')
print('pool 就绪：', len(os.listdir(pool)))
