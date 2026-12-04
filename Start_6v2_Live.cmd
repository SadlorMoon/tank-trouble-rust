@echo off
setlocal
cd /d "%~dp0"
title TankTrouble AI Arena — 6v2 Live Team Match (120Hz)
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

echo [TankTrouble 6v2 Live] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble 6v2 Live] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
echo [TankTrouble 6v2 Live] Launching 3x Striker + 3x Support (Red) vs 2x Laika (Blue)...
"%APP_EXE%" --120hz --labels ^
  --seat "bot:%PY_CMD% tools\sample_bots\striker_bot.py@red" ^
  --seat "bot:%PY_CMD% tools\sample_bots\striker_bot.py@red" ^
  --seat "bot:%PY_CMD% tools\sample_bots\striker_bot.py@red" ^
  --seat "bot:%PY_CMD% tools\sample_bots\support_bot.py@red" ^
  --seat "bot:%PY_CMD% tools\sample_bots\support_bot.py@red" ^
  --seat "bot:%PY_CMD% tools\sample_bots\support_bot.py@red" ^
  --seat "laika@blue" ^
  --seat "laika@blue"
if errorlevel 1 pause
endlocal
