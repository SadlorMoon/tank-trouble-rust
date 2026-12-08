@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 Cyber Cricket Shield + Items Brawl

echo.
echo ====================================================================
echo   TankTrouble Rust - Pure 4399 v4.0 Shield + Random Items Brawl
echo   Lineup : Master4399 vs Sniper vs Rusher vs Laika (120Hz Smooth)
echo   Arena  : 10x7 Large Maze + Spread Spawns (1080p Readable Tactical Map)
echo   Rules  : Every tank starts with Shield + Random 4399 Weapon
echo            2 initial crates + fast crate drops (max 5 on arena)
echo --------------------------------------------------------------------
echo   Hotkeys:
echo     B          : Toggle Shield+Items Brawl
echo     C          : Spawn Crate
echo     L          : Cycle Label Mode (Compact/Bubble/Off)
echo     X          : Trails
echo     F4         : 60/90/120/25Hz
echo     U          : Mute / Unmute original 4399 audio
echo     R          : Restart
echo ====================================================================
echo.

set "APP_EXE="
if exist "target\release\tank_debug_app.exe" (
    set "APP_EXE=target\release\tank_debug_app.exe"
) else if exist "target\debug\tank_debug_app.exe" (
    set "APP_EXE=target\debug\tank_debug_app.exe"
) else if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\release\tank_debug_app.exe" (
        set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
    )
)

if defined APP_EXE (
    echo [4399 Cricket Brawl] Using binary: %APP_EXE%
    "%APP_EXE%" --120hz --brawl --bot "cmd:python bots/master_4399_bot.py" --name Master4399 --bot "cmd:python bots/sniper_4399_bot.py" --name Sniper --bot "cmd:python bots/rusher_4399_bot.py" --name Rusher --bot laika --name Laika %*
) else (
    echo [4399 Cricket Brawl] Prebuilt binary not found. Building and launching via cargo...
    cargo run --release -p tank_debug_app -- --120hz --brawl --bot "cmd:python bots/master_4399_bot.py" --name Master4399 --bot "cmd:python bots/sniper_4399_bot.py" --name Sniper --bot "cmd:python bots/rusher_4399_bot.py" --name Rusher --bot laika --name Laika %*
)

if errorlevel 1 (
    echo.
    echo [ERROR] tank_debug_app exited with an error. Press any key to close.
    pause >nul
)
endlocal
