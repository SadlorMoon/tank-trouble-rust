@echo off
setlocal
cd /d "%~dp0"
title TankTrouble WASM Web Client (http://127.0.0.1:8080)

set "PY_CMD=python"
where python >nul 2>&1
if errorlevel 1 (
    where py >nul 2>&1
    if errorlevel 1 (
        echo [ERROR] Python 3 not found in PATH.
        pause >nul
        exit /b 1
    )
    set "PY_CMD=py"
)

if not exist "web\tank_wasm.wasm" (
    echo [TankTrouble Web] web\tank_wasm.wasm missing, rebuilding...
    call tools\build_wasm.cmd
    if errorlevel 1 exit /b 1
)

echo [TankTrouble Web] Open http://127.0.0.1:8080 in your browser (or http://^<LAN-IP^>:8080 on mobile).
echo [TankTrouble Web] Press Ctrl+C to stop server.
%PY_CMD% web\serve.py --host 0.0.0.0 --port 8080 %*
if errorlevel 1 pause
endlocal
