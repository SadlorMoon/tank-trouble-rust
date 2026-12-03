@echo off
chcp 65001 >nul
cd /d "%~dp0"
echo 启动 Rust 版纯 4399 原版机制：三 Laika FFA 混战（25Hz 原生帧 · 全 7 原版道具）
echo 快捷键：F 切换 25Hz原生/60Hz插值 | P 探针 | R 重开 | 1-8 试武器 | C 刷箱
cargo run --release -p tank_debug_app -- --ai-ffa 3 --native-25hz
pause
