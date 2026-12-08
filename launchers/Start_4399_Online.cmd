@echo off
setlocal
cd /d "%~dp0.."

set "APP_EXE="
if exist "target\release\tank_desktop.exe" (
    set "APP_EXE=target\release\tank_desktop.exe"
) else if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\release\tank_desktop.exe" (
        set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_desktop.exe"
    )
)

if defined APP_EXE (
    start "" "%APP_EXE%" --lan %*
    exit /b 0
)

echo [INFO] Building tank_desktop release (LAN mode)...
cargo run --release -p tank_desktop -- --lan %*
if errorlevel 1 pause
