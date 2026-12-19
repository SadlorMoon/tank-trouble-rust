#!/bin/bash
cd /tmp/claude-0/s/623721609840/scratchpad
last=0
while true; do
  now=$(date +%s); if [ $((now-last)) -ge 1200 ]; then ./checkpoint.sh >> checkpoint.log 2>&1; last=$now; fi
  if grep -q '"finished_all": true' progress.json 2>/dev/null || [ -f STOP ]; then ./checkpoint.sh >> checkpoint.log 2>&1; exit 0; fi
  pgrep -f "python3 run_all.py" >/dev/null || nohup setsid python3 run_all.py >> run_all.log 2>&1 &
  sleep 30
done
