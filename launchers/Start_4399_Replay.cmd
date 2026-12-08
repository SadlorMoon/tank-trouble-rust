@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 Replay & Endgame Takeover

set "REPLAY_FILE=%~1"
if "%REPLAY_FILE%"=="" (
    set "REPLAY_FILE=sample_replays\01_master_vs_laika.ttrep"
)

if not exist "%REPLAY_FILE%" (
    echo.
    echo ====================================================================
    echo   [ERROR] Replay file not found:
    echo     %REPLAY_FILE%
    echo.
    echo   Generate curated 4399 showcase replays by running:
    echo     python tools/cricket_tournament.py
    echo.
    echo   Or drag and drop any .ttrep replay file onto Start_4399_Replay.cmd
    echo ====================================================================
    echo.
    pause
    exit /b 1
)

echo.
echo ====================================================================
echo   TankTrouble Rust - Pure 4399 v4.0 Replay Studio
echo   File   : %REPLAY_FILE%
echo --------------------------------------------------------------------
echo   Hotkeys:
echo     Space      : Play / Pause replay
echo     Left/Right : Scrub timeline backward / forward
echo     [ / ]      : Decrease / Increase playback speed
echo     G          : Endgame Takeover (jump in and drive live!)
echo     Backspace  : Return to replay playback
echo     F4         : Cycle FPS (60Hz / 90Hz / 120Hz / 25Hz native)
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
    echo [4399 Replay] Using binary: %APP_EXE%
    "%APP_EXE%" --120hz --replay "%REPLAY_FILE%" %2 %3 %4 %5 %6 %7 %8 %9
) else (
    echo [4399 Replay] Prebuilt binary not found. Building and launching via cargo...
    cargo run --release -p tank_debug_app -- --120hz --replay "%REPLAY_FILE%" %2 %3 %4 %5 %6 %7 %8 %9
)

if errorlevel 1 (
    echo.
    echo [ERROR] tank_debug_app exited with an error. Press any key to close.
    pause >nul
)
endlocal
