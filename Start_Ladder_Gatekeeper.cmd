@echo off
setlocal
cd /d "%~dp0"
title TankTrouble AI Ladder - BO4 Gatekeeper Trial vs Official Laika (1500)
REM Use a pure-ASCII target dir so MinGW ld works even when repo is in a Chinese folder path.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

set "PY_CMD=python"
where python >nul 2>&1
if errorlevel 1 (
    where py >nul 2>&1
    if errorlevel 1 (
        echo [ERROR] Python 3 not found in PATH. Please install Python 3 to run sample bots.
        pause >nul
        exit /b 1
    )
    set "PY_CMD=py"
)

echo [TankTrouble Ladder] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble Ladder] Building release tank_ladder binary...
cargo build --release -p tank_ladder
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

if not exist "data\ladder" mkdir "data\ladder"
set "LADDER_EXE=%CARGO_TARGET_DIR%\release\tank_ladder.exe"
set "STORE_FILE=data\ladder\ladder.json"
set "REPLAY_OUT=data\ladder\gatekeeper_striker_bo4.ttrep"

echo.
echo [TankTrouble Ladder] Running mirrored BO4 Gatekeeper Trial:
echo   Candidate : StrikerBot (%PY_CMD% tools\sample_bots\striker_bot.py)
echo   Gatekeeper: Official Laika (1500 Anchor)
echo   Track     : code-bot-ffa (2 mirrored pairs = 4 rounds)
echo   Store     : %STORE_FILE%
echo.

"%LADDER_EXE%" gatekeeper ^
  --name "StrikerBot" ^
  --bot "%PY_CMD% tools\sample_bots\striker_bot.py" ^
  --track code-bot-ffa ^
  --pairs 2 ^
  --seed 2026 ^
  --min-wins 1 ^
  --timeout-ms 25 ^
  --store "%STORE_FILE%" ^
  --save-replay "%REPLAY_OUT%" %*

set "GK_EXIT=%ERRORLEVEL%"
echo.
if "%GK_EXIT%"=="0" (
    echo [TankTrouble Ladder] Gatekeeper Trial PASSED. Replay saved to %REPLAY_OUT%.
) else if "%GK_EXIT%"=="1" (
    echo [TankTrouble Ladder] Gatekeeper Trial completed with FAIL status. Replay saved to %REPLAY_OUT%.
) else (
    echo [ERROR] tank_ladder exited with error code %GK_EXIT%.
    pause
    exit /b %GK_EXIT%
)

echo.
echo [TankTrouble Ladder] Updated Leaderboard (%STORE_FILE%):
"%LADDER_EXE%" show --store "%STORE_FILE%" --track code-bot-ffa
echo.
pause
endlocal
