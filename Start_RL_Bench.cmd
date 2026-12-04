@echo off
setlocal
cd /d "%~dp0"
title TankTrouble RL - Multi-Threaded VecEnv Benchmark and Quick Demo Train
REM Use a pure-ASCII target dir so MinGW ld works even when repo is in a Chinese folder path.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

echo [TankTrouble RL] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble RL] Building release tank_rl binary...
cargo build --release -p tank_rl
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

if not exist "data\rl" mkdir "data\rl"
set "RL_EXE=%CARGO_TARGET_DIR%\release\tank_rl.exe"
set "POLICY_OUT=data\rl\demo_policy_gen3.json"

echo.
echo [TankTrouble RL] Step 1/2: Running multi-threaded VecEnv throughput benchmark...
echo   Command: tank_rl bench --envs 32 --threads 4 --ticks 300
"%RL_EXE%" bench --envs 32 --threads 4 --ticks 300
if errorlevel 1 (
    echo.
    echo [ERROR] VecEnv benchmark failed.
    pause
    exit /b 1
)

echo.
echo [TankTrouble RL] Step 2/2: Running quick 3-generation ES self-play demo train...
echo   Output : %POLICY_OUT%
"%RL_EXE%" train --generations 3 --envs 16 --threads 4 --ticks 150 --out "%POLICY_OUT%" %*
if errorlevel 1 (
    echo.
    echo [ERROR] Demo training failed.
    pause
    exit /b 1
)

echo.
echo [TankTrouble RL] Benchmark and 3-gen demo train complete. Policy saved to %POLICY_OUT%.
pause
endlocal
