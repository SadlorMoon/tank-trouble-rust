@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 v4.0 Online
REM Use a pure-ASCII target dir so MinGW ld works even inside Chinese folder paths.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-4399-target"

set "NET_URL=%~1"
if "%NET_URL%"=="" set "NET_URL=ws://127.0.0.1:18080"
set "NET_ROOM=%~2"
if "%NET_ROOM%"=="" set "NET_ROOM=lobby"
set "NET_NAME=%~3"
if "%NET_NAME%"=="" set "NET_NAME=Player"

echo [TankTrouble 4399 Online] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble 4399 Online] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
echo [TankTrouble 4399 Online] Connecting to %NET_URL% (room=%NET_ROOM%, name=%NET_NAME%)...
echo [TankTrouble 4399 Online] Lobby: B=Add Laika, Enter/Space=Start | In-game: F4=60/90/120/25Hz, R=Restart
"%APP_EXE%" --120hz --connect "%NET_URL%" --room "%NET_ROOM%" --name "%NET_NAME%" %4 %5 %6 %7 %8 %9
if errorlevel 1 pause
endlocal
