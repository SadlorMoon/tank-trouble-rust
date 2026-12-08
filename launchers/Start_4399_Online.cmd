@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 v4.0 Online

set "NET_URL=%~1"
if "%NET_URL%"=="" set "NET_URL=ws://127.0.0.1:18080"
set "NET_ROOM=%~2"
if "%NET_ROOM%"=="" set "NET_ROOM=lobby"
set "NET_NAME=%~3"
if "%NET_NAME%"=="" set "NET_NAME=Player"

set "APP_EXE="
if exist "target\release\tank_debug_app.exe" (
    set "APP_EXE=target\release\tank_debug_app.exe"
) else if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\release\tank_debug_app.exe" (
        set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
    )
)

echo [TankTrouble 4399 Online] Connecting to %NET_URL% ^(room=%NET_ROOM%, name=%NET_NAME%^)
echo [TankTrouble 4399 Online] Lobby: B=Add Laika, Enter/Space=Start ^| In-game: F4=60/90/120/25Hz, R=Restart
if defined APP_EXE (
    "%APP_EXE%" --120hz --connect "%NET_URL%" --room "%NET_ROOM%" --name "%NET_NAME%" %4 %5 %6 %7 %8 %9
) else (
    cargo run --release -p tank_debug_app -- --120hz --connect "%NET_URL%" --room "%NET_ROOM%" --name "%NET_NAME%" %4 %5 %6 %7 %8 %9
)
if errorlevel 1 pause
endlocal
