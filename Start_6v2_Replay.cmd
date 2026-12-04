@echo off
setlocal
cd /d "%~dp0"
title TankTrouble AI Arena — 6v2 Replay Workbench (120Hz)
REM Use a pure-ASCII target dir so MinGW ld works even when repo is in a Chinese folder path.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

echo [TankTrouble Replay Workbench] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble Replay Workbench] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
set "REPLAY_FILE=tools\sample_replays\match_6v2_sample.ttrep"
if not "%~1"=="" set "REPLAY_FILE=%~1"

echo [TankTrouble Replay Workbench] Opening replay: %REPLAY_FILE%
"%APP_EXE%" --replay "%REPLAY_FILE%"
if errorlevel 1 pause
endlocal
