@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

set "PORT=14399"
set "URL=http://127.0.0.1:%PORT%/"
set "CENT=C:\Users\Cue\Desktop\CentBrowserPortable\chrome.exe"

where node >nul 2>nul
if errorlevel 1 (
    echo [ERROR] node.js not found in PATH!
    pause
    exit /b 1
)

powershell -NoProfile -Command "try { $r = Invoke-WebRequest -UseBasicParsing -Uri '%URL%' -TimeoutSec 1; exit 0 } catch { exit 1 }" >nul 2>nul
if errorlevel 1 (
    echo Starting local Flash 3v3 Laika server on port %PORT% ...
    start "TankFlashServer" /min cmd /c "node ""%~dp0tools\serve_flash_2laika.mjs"""
    timeout /t 2 /nobreak >nul
)

if exist "%CENT%" (
    start "" "%CENT%" --start-fullscreen "%URL%"
) else (
    start "" "%URL%"
)

echo Launched Fullscreen 3v3: %URL%
endlocal
