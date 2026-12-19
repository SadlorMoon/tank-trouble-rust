#!/bin/bash
# 把进度推到仓库当前开发分支的 eval_runs/ 目录
S=/tmp/claude-0/s/623721609840/scratchpad; R=/home/user/tank-trouble-rust; D=$R/eval_runs/2026-12-19
mkdir -p $D
cp $S/results.jsonl $S/polluted.jsonl $S/pool_info.json $S/run_all.py $S/setup_pool.py $S/watchdog.sh $S/checkpoint.sh $D/ 2>/dev/null
cp $S/progress.json $S/report.md $D/ 2>/dev/null
cat > $D/README.md <<'EOF'
# 自建评测进度存档
恢复步骤（容器被回收后）：
1. `mkdir -p /tmp/ev && cp eval_runs/2026-12-19/{pool_info.json,results.jsonl,polluted.jsonl,run_all.py,setup_pool.py,watchdog.sh,checkpoint.sh} /tmp/ev/`
2. `python3 setup_pool.py /tmp/ev`（编译竞技场，搭 pool，编译 C++/Rust Bot）
3. 把 run_all.py 和 watchdog.sh、checkpoint.sh 里的目录改成 /tmp/ev，`nohup setsid ./watchdog.sh &`。脚本会读 results.jsonl 断点续跑。
EOF
cd $R && git add eval_runs && git -c user.name=claude -c user.email=noreply@anthropic.com commit -q -m "chore(eval): 评测进度存档 $(wc -l < $S/results.jsonl) 局

Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>
Claude-Session: https://claude.ai/code/session_0166uuuZyodvFC23MtNPvGpj" 2>&1 | tail -1
for i in 1 2 3 4; do git push -q -u origin claude/festive-planck-43p17e && break || sleep $((i*3)); done
