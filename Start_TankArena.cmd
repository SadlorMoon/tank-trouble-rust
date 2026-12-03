@echo off
setlocal
cd /d "%~dp0"
title TankTrouble AI Arena (Fullscreen 120Hz)
REM Use a pure-ASCII target dir so MinGW ld works even when repo is in a Chinese folder path.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"
echo [TankTrouble AI Arena] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble AI Arena] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)
set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
if not "%~1"=="" (
    echo [TankTrouble AI Arena] Launching replay: %~1
    "%APP_EXE%" --replay "%~1"
    goto :done
)
echo [TankTrouble AI Arena] Launching Fullscreen 120Hz Arena...
"%APP_EXE%" --120hz --seat mouse --seat p1 --seat laika --seat laika --seat laika --seat laika
:done
if errorlevel 1 pause
endlocal
