@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo 启动 4399 原版 Flash 纯原版机制 AI 对战观战台（默认加载：双 Laika 原版全 7 道具）
start "" "http://127.0.0.1:14399/?mode=2ai_all"
node tools/serve_flash_2laika.mjs
pause
