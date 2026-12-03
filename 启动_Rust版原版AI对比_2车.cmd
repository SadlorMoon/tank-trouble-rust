@echo off
cd /d "%~dp0"
echo [Rust] Pure 4399 2-Tank Laika FFA (25Hz native, all 7 classic weapons)
echo Hotkeys: F4 = 25Hz/60Hz, P = probes, R = restart, 1-8 = weapons, C = crate
cargo run --release -p tank_debug_app -- --ai-ffa 2 --native-25hz
pause
