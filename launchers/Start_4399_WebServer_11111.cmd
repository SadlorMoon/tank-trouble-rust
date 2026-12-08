@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble 4399 v4.0 - Unified Web + Online Server (:11111)

echo.
echo ====================================================================
echo   TankTrouble Rust - Pure 4399 v4.0 Unified Web + Multiplayer Server
echo   Port   : 0.0.0.0:11111 (HTTP Web/Mobile + WebSocket /ws)
echo   Modes  : Classic / Shield Brawl (2-Hit) / 10x7 Large Maze / 2v2
echo ====================================================================
echo.

set "SRV_EXE="
if exist "target\release\tank_server.exe" (
    set "SRV_EXE=target\release\tank_server.exe"
) else if exist "target\debug\tank_server.exe" (
    set "SRV_EXE=target\debug\tank_server.exe"
)

if defined SRV_EXE (
    echo [4399 Server] Launching %SRV_EXE% on 0.0.0.0:11111 ...
    "%SRV_EXE%" --bind 0.0.0.0:11111 --web-dir web %*
) else (
    echo [4399 Server] Prebuilt binary not found. Building and launching via cargo...
    cargo run --release -p tank_server -- --bind 0.0.0.0:11111 --web-dir web %*
)

if errorlevel 1 (
    echo.
    echo [ERROR] tank_server exited with an error. Press any key to close.
    pause >nul
)
endlocal
