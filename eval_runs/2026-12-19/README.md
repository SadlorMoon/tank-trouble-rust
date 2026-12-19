# 自建评测进度存档
恢复步骤（容器被回收后）：
1. `mkdir -p /tmp/ev && cp eval_runs/2026-12-19/{pool_info.json,results.jsonl,polluted.jsonl,run_all.py,setup_pool.py,watchdog.sh,checkpoint.sh} /tmp/ev/`
2. `python3 setup_pool.py /tmp/ev`（编译竞技场，搭 pool，编译 C++/Rust Bot）
3. 把 run_all.py 和 watchdog.sh、checkpoint.sh 里的目录改成 /tmp/ev，`nohup setsid ./watchdog.sh &`。脚本会读 results.jsonl 断点续跑。
