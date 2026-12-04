@echo off
setlocal
cd /d "%~dp0"
title TankTrouble Desktop Online Client (120Hz)
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

set "WS_URL=%~1"
if "%WS_URL%"=="" set "WS_URL=ws://127.0.0.1:18080"
set "ROOM_ID=%~2"
if "%ROOM_ID%"=="" set "ROOM_ID=lobby"
set "PLAYER_NAME=%~3"
if "%PLAYER_NAME%"=="" set "PLAYER_NAME=Player"

echo [TankTrouble Net Client] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble Net Client] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
echo [TankTrouble Net Client] Connecting to %WS_URL% (room=%ROOM_ID%, name=%PLAYER_NAME%)...
echo [Tip] In Lobby as Host: press B to add Laika AI, Enter/Space to start match, R to restart round.
"%APP_EXE%" --120hz --labels --connect "%WS_URL%" --room "%ROOM_ID%" --name "%PLAYER_NAME%"
if errorlevel 1 pause
endlocal
