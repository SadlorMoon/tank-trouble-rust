@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - 4399 v4.0 Server

set "SRV_EXE="
if exist "target\release\tank_server.exe" (
    set "SRV_EXE=target\release\tank_server.exe"
) else if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\release\tank_server.exe" (
        set "SRV_EXE=%CARGO_TARGET_DIR%\release\tank_server.exe"
    )
)

if "%~1"=="" (
    echo [TankTrouble 4399 Server] Listening on 0.0.0.0:18080 ...
    if defined SRV_EXE (
        "%SRV_EXE%" --bind 0.0.0.0:18080
    ) else (
        cargo run --release -p tank_server -- --bind 0.0.0.0:18080
    )
) else (
    echo [TankTrouble 4399 Server] Launching with custom args: %*
    if defined SRV_EXE (
        "%SRV_EXE%" %*
    ) else (
        cargo run --release -p tank_server -- %*
    )
)
if errorlevel 1 pause
endlocal
