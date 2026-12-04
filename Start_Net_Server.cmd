@echo off
setlocal
cd /d "%~dp0"
title TankTrouble Multiplayer Server (ws://0.0.0.0:18080)
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

echo [TankTrouble Server] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble Server] Building release binary...
cargo build --release -p tank_server
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "SRV_EXE=%CARGO_TARGET_DIR%\release\tank_server.exe"
echo [TankTrouble Server] Starting authoritative 25Hz WebSocket server on 0.0.0.0:18080 ...
"%SRV_EXE%" --bind 0.0.0.0:18080 %*
if errorlevel 1 pause
endlocal
