@echo off
cd /d "%~dp0"
echo [Flash 4399] Pure 4399 AI Spectator (default: 2-Tank Laika, all 7 classic weapons)
start "" "http://127.0.0.1:14399/?mode=2ai_all"
node tools/serve_flash_2laika.mjs
pause
