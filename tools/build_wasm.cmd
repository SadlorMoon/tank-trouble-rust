@echo off
setlocal
cd /d "%~dp0.."
set "RUSTFLAGS="

where wasm-bindgen >nul 2>&1
if errorlevel 1 (
    echo [ERROR] wasm-bindgen not found on PATH.
    echo Install it with: cargo install wasm-bindgen-cli
    exit /b 1
)

echo [TankTrouble 4399 WASM] Building tank_web for wasm32-unknown-unknown (release)...
cargo build -p tank_web --target wasm32-unknown-unknown --release
if errorlevel 1 (
    echo.
    echo [ERROR] WASM build failed.
    echo Ensure target is installed: rustup target add wasm32-unknown-unknown
    exit /b 1
)

set "WASM_SRC=target\wasm32-unknown-unknown\release\tank_web.wasm"
if defined CARGO_TARGET_DIR (
    if exist "%CARGO_TARGET_DIR%\wasm32-unknown-unknown\release\tank_web.wasm" (
        set "WASM_SRC=%CARGO_TARGET_DIR%\wasm32-unknown-unknown\release\tank_web.wasm"
    )
)

if not exist "%WASM_SRC%" (
    echo [ERROR] Built WASM file not found at: %WASM_SRC%
    exit /b 1
)

if not exist "web\pkg" mkdir "web\pkg"
echo [TankTrouble 4399 WASM] Running wasm-bindgen into web/pkg...
wasm-bindgen --target web --out-dir web/pkg "%WASM_SRC%"
if errorlevel 1 (
    echo [ERROR] wasm-bindgen failed for %WASM_SRC%
    exit /b 1
)

if exist "web\pkg\.gitignore" del /F /Q "web\pkg\.gitignore"
if exist "web\pkg\tank_web.d.ts" del /F /Q "web\pkg\tank_web.d.ts"
if exist "web\pkg\tank_web_bg.wasm.d.ts" del /F /Q "web\pkg\tank_web_bg.wasm.d.ts"

echo [TankTrouble 4399 WASM] Built web\pkg\tank_web.js and web\pkg\tank_web_bg.wasm successfully.
endlocal
exit /b 0
