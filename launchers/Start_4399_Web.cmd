@echo off
setlocal
cd /d "%~dp0.."
title TankTrouble Rust - Pure 4399 Web & Mobile Client

if not exist "web\tank_wasm.wasm" (
    echo [TankTrouble 4399 Web] web\tank_wasm.wasm not found, running tools\build_wasm.cmd...
    call "tools\build_wasm.cmd"
    if errorlevel 1 (
        echo [WARNING] Could not auto-build tank_wasm.wasm. Starting HTTP server anyway.
    )
)

echo.
echo ====================================================================
echo   TankTrouble Rust - Pure 4399 v4.0 Web ^& Mobile Client
echo   Open in browser: http://127.0.0.1:8080
echo   Multiplayer tip: Start Start_4399_Server.cmd on port 18080 first
echo ====================================================================
echo.

where python >nul 2>&1
if not errorlevel 1 (
    python "web\serve.py" --host 0.0.0.0 --port 8080 %*
    goto :done
)

where py >nul 2>&1
if not errorlevel 1 (
    py -3 "web\serve.py" --host 0.0.0.0 --port 8080 %*
    goto :done
)

echo [ERROR] Python 3 was not found in PATH. Please install Python 3.
pause
exit /b 1

:done
if errorlevel 1 pause
endlocal
