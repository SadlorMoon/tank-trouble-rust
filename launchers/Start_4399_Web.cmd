@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - Pure 4399 Web ^& Online Client (:8080)

if not exist "web\tank_wasm.wasm" (
    echo [TankTrouble 4399 Web] web\tank_wasm.wasm not found, running tools\build_wasm.cmd...
    call "tools\build_wasm.cmd"
    if errorlevel 1 (
        echo [WARNING] Could not auto-build tank_wasm.wasm. Starting server anyway.
    )
)

echo.
echo ====================================================================
echo   TankTrouble Rust - Pure 4399 v4.0 Unified Web ^& Online Server
echo   Open in browser: http://127.0.0.1:8080
echo ====================================================================
echo.

set "SRV_EXE="
if exist "target\release\tank_server.exe" (
    set "SRV_EXE=target\release\tank_server.exe"
) else if exist "target\debug\tank_server.exe" (
    set "SRV_EXE=target\debug\tank_server.exe"
) else if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\release\tank_server.exe" (
        set "SRV_EXE=%CARGO_TARGET_DIR%\release\tank_server.exe"
    )
)

if defined SRV_EXE (
    "%SRV_EXE%" --bind 0.0.0.0:8080 --web-dir web %*
) else (
    cargo run --release -p tank_server -- --bind 0.0.0.0:8080 --web-dir web %*
)
if errorlevel 1 pause
endlocal
