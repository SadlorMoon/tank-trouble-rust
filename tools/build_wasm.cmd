@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0.." || exit /b 1
set "RUSTFLAGS="

rem Cargo.lock is generated TOML. Match the exact package, never a dependency
rem string or wasm-bindgen-{macro,shared,...}. Fail closed on multiple versions.
set "BINDGEN_VERSION="
set "IN_BINDGEN="
if not exist Cargo.lock goto :invalid_lock
for /f "tokens=1,2,*" %%A in (Cargo.lock) do (
    if "%%A"=="[[package]]" set "IN_BINDGEN="
    if "%%A"=="name" if "%%~C"=="wasm-bindgen" set "IN_BINDGEN=1"
    if "%%A"=="version" if defined IN_BINDGEN (
        if defined BINDGEN_VERSION goto :invalid_lock
        set "BINDGEN_VERSION=%%~C"
        set "IN_BINDGEN="
    )
)
if not defined BINDGEN_VERSION goto :invalid_lock
set "CLI_VERSION="
for /f "tokens=1,2" %%A in ('wasm-bindgen --version 2^>nul') do if "%%A"=="wasm-bindgen" set "CLI_VERSION=%%B"
if not "%CLI_VERSION%"=="%BINDGEN_VERSION%" (
    echo [ERROR] Expected wasm-bindgen %BINDGEN_VERSION% from Cargo.lock; found "%CLI_VERSION%".
    echo Install it with: cargo install wasm-bindgen-cli --version %BINDGEN_VERSION% --locked
    exit /b 1
)

rem Pin the output location before Cargo runs so a global build.target-dir
rem cannot make us package a stale file from the default target folder.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=target"
echo [TankTrouble 4399 WASM] Building tank_web and tank_sim_wasm...
cargo build -p tank_web -p tank_sim_wasm --target wasm32-unknown-unknown --release --locked
if errorlevel 1 (
    echo [ERROR] WASM build failed. Ensure target is installed: rustup target add wasm32-unknown-unknown
    exit /b 1
)

set "RELEASE=%CARGO_TARGET_DIR%\wasm32-unknown-unknown\release"
if not exist "web\pkg" mkdir "web\pkg" || exit /b 1
rem The debug name section is a third of a megabyte nobody downloads for.
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir web/pkg "%RELEASE%\tank_web.wasm" || exit /b 1
copy /y "%RELEASE%\tank_sim_wasm.wasm" "sdk\sim.wasm" >nul || exit /b 1

for %%F in (".gitignore" "tank_web.d.ts" "tank_web_bg.wasm.d.ts") do (
    if exist "web\pkg\%%~F" del /F /Q "web\pkg\%%~F" || exit /b 1
)
echo [TankTrouble 4399 WASM] Built web\pkg\tank_web.js, web\pkg\tank_web_bg.wasm, and sdk\sim.wasm.
exit /b 0

:invalid_lock
echo [ERROR] Expected exactly one wasm-bindgen package/version in Cargo.lock.
exit /b 1
