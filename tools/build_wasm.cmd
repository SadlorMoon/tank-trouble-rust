@echo off
setlocal
cd /d "%~dp0"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

echo [WASM Build] Building tank_wasm (wasm32-unknown-unknown --release)...
cargo build -p tank_wasm --target wasm32-unknown-unknown --release
if errorlevel 1 (
    echo [ERROR] WASM build failed. Make sure wasm32-unknown-unknown target is installed:
    echo         rustup target add wasm32-unknown-unknown
    exit /b 1
)

copy /Y "%CARGO_TARGET_DIR%\wasm32-unknown-unknown\release\tank_wasm.wasm" "web\tank_wasm.wasm" >nul
echo [WASM Build] Updated web\tank_wasm.wasm successfully.
endlocal
