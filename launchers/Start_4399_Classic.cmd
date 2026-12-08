@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 v4.0 Classic
REM Use a pure-ASCII target dir so MinGW ld works even inside Chinese folder paths.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-4399-target"

echo [TankTrouble 4399] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble 4399] Building release binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
echo [TankTrouble 4399] Launching... (Press F4 to cycle 60Hz / 120Hz / 25Hz)
"%APP_EXE%" %*
if errorlevel 1 pause
endlocal
