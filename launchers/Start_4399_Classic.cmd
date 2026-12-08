@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 v4.0 Classic

set "APP_EXE="
if exist "target\release\tank_debug_app.exe" (
    set "APP_EXE=target\release\tank_debug_app.exe"
) else if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\release\tank_debug_app.exe" (
        set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
    )
)

if defined APP_EXE (
    echo [TankTrouble 4399] Launching %APP_EXE% ... ^(Press F4 to cycle 60Hz / 90Hz / 120Hz / 25Hz^)
    "%APP_EXE%" %*
) else (
    echo [TankTrouble 4399] Building and launching release binary...
    cargo run --release -p tank_debug_app -- %*
)
if errorlevel 1 pause
endlocal
