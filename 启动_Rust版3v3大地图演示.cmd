@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
    echo [ERROR] cargo not found in PATH!
    pause
    exit /b 1
)

echo Building and launching Rust 3v3 team demo ...
cargo run -p tank_debug_app --release -- --3v3
if errorlevel 1 pause
endlocal
