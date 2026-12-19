#!/usr/bin/env python3
"""坦克 Bot 自建评测：全自动后台脚本（不调用任何大模型，不耗额度）。

阶段：A 经典1v1全循环 → 取前16名(+Laika) → T2/T3/T4 同Bot成队的2v2/3v3/4v4
      → 乱斗1v1 → 道具战相同 → 道具战不同 → 出报告。
动态并发：最多 MAXW 个并发，窗口内“有人超时”的局占比高就减 1，连续干净就加 1。
超时重跑：带超时的局不计成绩（记入 polluted.jsonl），阶段主队列打完后，
          在“完全独占机器”（并发=1）时重跑；独占仍超时才说明是 Bot 自己慢，记录并标记 slow。
断点续跑：重新运行同一命令即可，已完成的局不会重打。
用法：python3 run_all.py            （前台）
      nohup setsid python3 run_all.py > run_all.log 2>&1 &   （后台）
停止：touch STOP 文件（打完手头的局后安全退出），或 kill 进程。
"""
import os, sys, json, subprocess, threading, time, math, random, collections, shutil

S = os.path.dirname(os.path.abspath(__file__))
A = '/home/user/tank-trouble-rust/target/release/tank_arena'
RES = S + '/results.jsonl'
POL = S + '/polluted.jsonl'
PROG = S + '/progress.json'
MAXW = int(os.environ.get('MAXW', 4))
WINDOW = 20
TOP_N = 16
GAME_TIMEOUT = 300

names = sorted(d for d in os.listdir(S + '/pool'))
allb = names + ['laika']

# (阶段名, 每队人数, 额外参数, 每对种子数(再×2换边))
STAGES = [
    ('A',  1, [], 4),
    ('T2', 2, [], 4),
    ('T3', 3, [], 3),
    ('T4', 4, [], 3),
    ('brawl', 1, ['--mode', 'brawl'], 4),
    ('item_same', 1, ['--mode', 'item', '--item-mode', 'same'], 4),
    ('item_diff', 1, ['--mode', 'item', '--item-mode', 'different'], 4),
]
SEED_BASE = {'A': 7000000, 'T2': 8000000, 'T3': 8100000, 'T4': 8200000,
             'brawl': 8300000, 'item_same': 8400000, 'item_diff': 8500000}


def log(*a):
    print(time.strftime('%H:%M:%S'), *a, flush=True)


def spec(n):
    if n == 'laika':
        return ['--bot', 'laika']
    c = json.load(open(f'{S}/pool/{n}/bot.json'))['command']
    c = ['python3' if x == 'python' else x for x in c]
    return ['--bot', 'cmd:' + ' '.join(c)]


def build_cmd(job):
    st, a, b, seed, n, extra = job['stage'], job['a'], job['b'], job['seed'], job['n'], job['extra']
    cmd = [A]
    dirs = []
    slot = 0
    for who in [a] * n + [b] * n:
        cmd += spec(who)
        if who != 'laika':
            dirs += ['--bot-dir', f'{slot}:{S}/pool/{who}']
        slot += 1
    cmd += dirs
    if n > 1:
        cmd += ['--teams', ','.join(['0'] * n + ['1'] * n)]
    cmd += ['--seed', str(seed), '--rounds', '1', '--json'] + extra
    return cmd


def key(r):
    return (r['stage'], r['a'], r['b'], r['seed'])


# ---------------- 读入已有结果（断点续跑） ----------------
done = set()
if not os.path.exists(RES):
    old = S + '/stageA.jsonl'
    if os.path.exists(old):   # 导入之前跑过的 A 阶段结果（当时是并发2，未发现超时的才保留）
        with open(RES, 'w') as f:
            for l in open(old):
                r = json.loads(l)
                if 'w' in r and sum(r['to']) == 0 and not any(r['crash']) and 'err' not in r:
                    r['stage'] = 'A'; r['n'] = 1
                    f.write(json.dumps(r) + '\n')
for l in open(RES) if os.path.exists(RES) else []:
    r = json.loads(l); done.add(key(r))

lock = threading.Lock()
resf = open(RES, 'a')
polf = open(POL, 'a')
slow = set()          # 独占也超时的 Bot（自己就慢，不再算“机器压力”）
state = dict(limit=MAXW, active=0, stage='', total=0, finished=0, polluted=0, t0=time.time(),
             window=collections.deque(maxlen=WINDOW), clean_windows=0, since_adjust=0)
cv = threading.Condition()


def write_prog(extra=None):
    d = dict(stage=state['stage'], finished=state['finished'], total=state['total'],
             limit=state['limit'], active=state['active'], polluted_total=state['polluted'],
             slow_bots=sorted(slow), elapsed_s=round(time.time() - state['t0']),
             updated=time.strftime('%F %T'))
    if extra: d.update(extra)
    json.dump(d, open(PROG, 'w'), ensure_ascii=False, indent=1)


def play(job):
    """打一局，返回 record（含 pol=是否被超时污染）。"""
    cmd = build_cmd(job)
    rec = dict(stage=job['stage'], a=job['a'], b=job['b'], seed=job['seed'], n=job['n'])
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=GAME_TIMEOUT)
        o = json.loads(r.stdout.strip().splitlines()[-1]); ps = o['per_slot']
        rec.update(w=[p['wins'] for p in ps], d=ps[0]['draws'], ticks=o['total_ticks'],
                   to=[p['timeouts'] for p in ps], inv=[p['invalid_replies'] for p in ps],
                   crash=[p['crashed_at'] for p in ps], lat=[p['max_latency_ms'] for p in ps])
    except Exception as e:
        rec['err'] = str(e)[:200]
    return rec


def tainted(rec):
    """超时或运行出错的局不能直接采信（崩溃是 Bot 自己的事，不算污染）。"""
    return 'err' in rec or sum(rec.get('to', [0])) > 0


def timeout_bots(rec):
    n = rec['n']; s = set()
    for i, t in enumerate(rec.get('to', [])):
        if t > 0:
            s.add(rec['a'] if i < n else rec['b'])
    return s


def adjust(rec):
    """每打完一局调用：按窗口内的超时占比调整并发上限。"""
    pressure = tainted(rec) and not (timeout_bots(rec) and timeout_bots(rec) <= slow)
    state['window'].append(1 if pressure else 0)
    state['since_adjust'] += 1
    if state['since_adjust'] >= WINDOW // 2 and len(state['window']) == WINDOW:
        frac = sum(state['window']) / WINDOW
        old = state['limit']
        if frac >= 0.20 and old > 2:
            state['limit'] = max(1, old - 2); state['clean_windows'] = 0
        elif frac >= 0.10 and old > 1:
            state['limit'] = old - 1; state['clean_windows'] = 0
        elif frac == 0:
            state['clean_windows'] += 1
            if state['clean_windows'] >= 3 and old < MAXW:
                state['limit'] = old + 1; state['clean_windows'] = 0
        else:
            state['clean_windows'] = 0
        state['since_adjust'] = 0
        if state['limit'] != old:
            log(f'并发 {old} → {state["limit"]}（窗口超时占比 {frac:.0%}）')
            state['window'].clear()


def run_queue(jobs, solo_retry=False):
    """跑一批 job；带超时的局返回到 retry 列表里。solo_retry=True 时是独占重跑。"""
    q = collections.deque(jobs)
    retry = []
    threads = []

    def worker():
        while True:
            if os.path.exists(S + '/STOP'):
                return
            with cv:
                while state['active'] >= state['limit']:
                    cv.wait(1)
                with lock:
                    if not q: return
                    job = q.popleft()
                state['active'] += 1
            try:
                rec = play(job)
            finally:
                with cv:
                    state['active'] -= 1; cv.notify_all()
            with lock:
                state['finished'] += 1
                if tainted(rec):
                    state['polluted'] += 1
                    rec['pollution_attempt_solo'] = solo_retry
                    polf.write(json.dumps(rec) + '\n'); polf.flush()
                    if solo_retry:
                        # 独占重跑仍超时：Bot 自己慢，如实记录（标 slow），出错则放弃该局
                        if 'err' not in rec:
                            rec['slow'] = True
                            for b in timeout_bots(rec): slow.add(b)
                            resf.write(json.dumps(rec) + '\n'); resf.flush(); done.add(key(rec))
                    else:
                        retry.append(job)
                else:
                    resf.write(json.dumps(rec) + '\n'); resf.flush(); done.add(key(rec))
                if not solo_retry:
                    adjust(rec)
                if state['finished'] % 25 == 0:
                    write_prog()
                if state['finished'] % 200 == 0:
                    el = time.time() - state['t0']
                    log(f'[{state["stage"]}] {state["finished"]}/{state["total"]} 并发={state["limit"]} 污染累计={state["polluted"]}')

    n_threads = 1 if solo_retry else MAXW
    if solo_retry:
        state['limit'] = 1
    for _ in range(n_threads):
        t = threading.Thread(target=worker); t.start(); threads.append(t)
    for t in threads: t.join()
    return retry


# ---------------- 评分 ----------------
def bt(P, W, N, it=300):
    s = {p: 1.0 for p in P}
    for _ in range(it):
        ns = {}
        for p in P:
            w = sum(W[(p, q)] for q in P if q != p) + 0.01
            den = sum(N[(p, q)] / (s[p] + s[q]) for q in P if q != p and N[(p, q)]) + 1e-9
            ns[p] = w / den
        g = math.exp(sum(math.log(v) for v in ns.values()) / len(ns))
        s = {p: v / g for p, v in ns.items()}
    return s


def load_stage(stage):
    rs = []
    for l in open(RES):
        r = json.loads(l)
        if r['stage'] == stage and 'w' in r: rs.append(r)
    return rs


def rate(rs, boot=0):
    W = collections.defaultdict(float); N = collections.defaultdict(int)
    for r in rs:
        n = r['n']; wa, wb, d = r['w'][0], r['w'][n], r['d']
        a, b = r['a'], r['b']
        W[(a, b)] += wa + .5 * d; W[(b, a)] += wb + .5 * d; N[(a, b)] += 1; N[(b, a)] += 1
    P = sorted({x for k in N for x in k})
    if not P: return {}, {}, {}, {}
    s = bt(P, W, N)
    elo = {p: 400 * math.log10(s[p]) for p in P}
    lk = elo.get('laika', 0)
    elo = {p: elo[p] - lk for p in P}
    sc = {p: (sum(W[(p, q)] for q in P if q != p), sum(N[(p, q)] for q in P if q != p)) for p in P}
    ci = {}
    if boot:
        by = collections.defaultdict(list)
        for r in rs: by[(r['a'], r['b'])].append(r)
        rng = random.Random(7); bs = collections.defaultdict(list)
        for _ in range(boot):
            W2 = collections.defaultdict(float); N2 = collections.defaultdict(int)
            for (a, b), L in by.items():
                for r in rng.choices(L, k=len(L)):
                    n = r['n']; wa, wb, d = r['w'][0], r['w'][n], r['d']
                    W2[(a, b)] += wa + .5 * d; W2[(b, a)] += wb + .5 * d; N2[(a, b)] += 1; N2[(b, a)] += 1
            s2 = bt(P, W2, N2, 60); l2 = 400 * math.log10(s2.get('laika', 1)) if 'laika' in s2 else 0
            for p in P: bs[p].append(400 * math.log10(s2[p]) - l2)
        for p in P:
            v = sorted(bs[p]); ci[p] = (v[int(.1 * len(v))], v[int(.9 * len(v)) - 1])
    return elo, sc, ci, (W, N)


def top_players():
    rs = load_stage('A')
    elo, sc, ci, _ = rate(rs)
    ranked = sorted([p for p in elo if p != 'laika'], key=lambda p: -elo[p])[:TOP_N]
    return ranked + ['laika']


def report(final=False):
    info = json.load(open(S + '/pool_info.json'))
    info['laika'] = dict(name='Laika(内置)', model='-', effort='', round='-', lang='Rust')
    out = [f'# 自建评测报告（{time.strftime("%F %T")}）\n',
           '分数 = 相对 Laika 的 Bradley-Terry 分（Laika=0；每 +400 分≈对 Laika 胜负比 10:1）；区间为自助法 80%。',
           '成对局均已左右换边；带超时的局已剔除并在独占机器上重跑。\n']
    ranks = {}
    for st, n, _, _ in STAGES:
        rs = load_stage(st)
        if not rs: continue
        elo, sc, ci, _ = rate(rs, boot=40)
        order = sorted(elo, key=lambda p: -elo[p])
        slowrs = sum(1 for r in rs if r.get('slow'))
        out += [f'\n## {st}（每队 {n} 人；{len(rs)} 局，其中 Bot 自身超时的局 {slowrs}）\n',
                '| 名次 | Bot | 来源(模型/强度/轮次) | 语言 | 分 | 80%区间 | 得分率 | 局数 |', '|--|--|--|--|--|--|--|--|']
        for i, p in enumerate(order, 1):
            I = info[p]; w, t = sc[p]; c = ci.get(p, (0, 0))
            out.append(f"| {i} | {I['name']} ({p}) | {I['model']}/{I['effort']}/{I['round']} | {I['lang']} | {elo[p]:+.0f} | {c[0]:+.0f}~{c[1]:+.0f} | {w / t:.0%} | {t} |")
            ranks.setdefault(p, {})[st] = i
    # 综合：前 TOP_N 在各阶段名次均值
    tops = [p for p in ranks if all(st in ranks[p] for st, *_ in STAGES if load_stage(st))]
    if final and tops:
        out += ['\n## 综合（各项名次平均，只含进入多项复赛的选手）\n', '| 综合 | Bot | ' + ' | '.join(s for s, *_ in STAGES) + ' | 平均名次 |', '|--|--|' + '--|' * (len(STAGES) + 1)]
        avg = {p: sum(ranks[p].values()) / len(ranks[p]) for p in tops}
        for i, p in enumerate(sorted(tops, key=lambda p: avg[p]), 1):
            out.append(f"| {i} | {info[p]['name']} ({p}) | " + ' | '.join(str(ranks[p].get(st, '-')) for st, *_ in STAGES) + f' | {avg[p]:.1f} |')
    open(S + '/report.md', 'w').write('\n'.join(out))


# ---------------- 主流程 ----------------
def make_jobs(stage, n, extra, seeds, players):
    jobs = []
    for i, a in enumerate(players):
        for b in players[i + 1:]:
            for k in range(seeds):
                seed = SEED_BASE[stage] + k * 1009 + (i * 131) % 997
                for x, y in ((a, b), (b, a)):
                    j = dict(stage=stage, a=x, b=y, seed=seed, n=n, extra=extra)
                    if key(j) not in done: jobs.append(j)
    random.Random(1).shuffle(jobs)
    return jobs


def main():
    log(f'启动：并发上限 {MAXW}，已有结果 {len(done)} 局')
    for st, n, extra, seeds in STAGES:
        if os.path.exists(S + '/STOP'): break
        players = allb if st == 'A' else top_players()
        if st != 'A':
            log(f'[{st}] 参赛：{players}')
        jobs = make_jobs(st, n, extra, seeds, players)
        state.update(stage=st, total=len(jobs), finished=0, limit=min(state['limit'] + 1, MAXW))
        log(f'[{st}] 待打 {len(jobs)} 局')
        retry = run_queue(jobs)
        if retry and not os.path.exists(S + '/STOP'):
            log(f'[{st}] 超时重跑 {len(retry)} 局（独占机器，并发 1）')
            state['total'] += len(retry)
            run_queue(retry, solo_retry=True)
            state['limit'] = MAXW
        write_prog(); report()
        log(f'[{st}] 完成；阶段报告已更新 report.md')
    report(final=True)
    write_prog(dict(finished_all=not os.path.exists(S + '/STOP')))
    log('全部结束，report.md 已生成')


if __name__ == '__main__':
    if len(sys.argv) > 1 and sys.argv[1] == 'report':
        report(final=True); print(open(S + '/report.md').read()[:3000]); sys.exit()
    main()
