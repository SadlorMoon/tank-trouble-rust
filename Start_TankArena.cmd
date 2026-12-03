@echo off
setlocal
cd /d "%~dp0"
title TankTrouble AI Arena (Release 120Hz)
echo [TankTrouble AI Arena] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)
if not "%~1"=="" (
    echo [TankTrouble AI Arena] Launching replay: %~1
    "target\release\tank_debug_app.exe" --replay "%~1"
    goto :done
)
echo [TankTrouble AI Arena] Launching 120Hz Arena...
echo Tip: Click top-left [Menu] or press Esc to edit 2-16 seats, settings, and keybinds.
"target\release\tank_debug_app.exe" --seat mouse --seat p1 --seat hunter --seat dodger --seat laika --seat laika
:done
if errorlevel 1 pause
endlocal
