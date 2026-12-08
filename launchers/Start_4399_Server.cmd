@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 v4.0 Server
REM Use a pure-ASCII target dir so MinGW ld works even inside Chinese folder paths.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-4399-target"

echo [TankTrouble 4399 Server] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble 4399 Server] Building release binary...
cargo build --release -p tank_server
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "SERVER_EXE=%CARGO_TARGET_DIR%\release\tank_server.exe"
if "%~1"=="" (
    echo [TankTrouble 4399 Server] Listening on 0.0.0.0:18080...
    "%SERVER_EXE%" --bind 0.0.0.0:18080
) else (
    echo [TankTrouble 4399 Server] Launching with custom args: %*
    "%SERVER_EXE%" %*
)
if errorlevel 1 pause
endlocal
