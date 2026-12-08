@echo off
setlocal
cd /d "%~dp0.."
set "RUSTFLAGS="

echo [TankTrouble 4399 WASM] Building tank_wasm for wasm32-unknown-unknown (release)...
cargo build -p tank_wasm --target wasm32-unknown-unknown --release
if errorlevel 1 (
    echo.
    echo [ERROR] WASM build failed.
    echo Ensure target is installed: rustup target add wasm32-unknown-unknown
    exit /b 1
)

set "WASM_SRC=target\wasm32-unknown-unknown\release\tank_wasm.wasm"
if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\wasm32-unknown-unknown\release\tank_wasm.wasm" (
        set "WASM_SRC=%CARGO_TARGET_DIR%\wasm32-unknown-unknown\release\tank_wasm.wasm"
    )
)

if not exist "%WASM_SRC%" (
    echo [ERROR] Built WASM file not found at: %WASM_SRC%
    exit /b 1
)

if not exist "web" mkdir "web"
copy /Y "%WASM_SRC%" "web\tank_wasm.wasm" >nul
if errorlevel 1 (
    echo [ERROR] Failed to copy %WASM_SRC% to web\tank_wasm.wasm
    exit /b 1
)

echo [TankTrouble 4399 WASM] Copied to web\tank_wasm.wasm successfully.
endlocal
exit /b 0
