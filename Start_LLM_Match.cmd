@echo off
setlocal
cd /d "%~dp0"
title TankTrouble AI Arena - Live LLM Agent vs Laika (120Hz)
REM Use a pure-ASCII target dir so MinGW ld works even when repo is in a Chinese folder path.
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%LOCALAPPDATA%\tank-trouble-arena-target"

set "PY_CMD=python"
where python >nul 2>&1
if errorlevel 1 (
    where py >nul 2>&1
    if errorlevel 1 (
        echo [ERROR] Python 3 not found in PATH. Please install Python 3 to run llm_agent_bridge.py.
        pause >nul
        exit /b 1
    )
    set "PY_CMD=py"
)

set "LLM_ARGS=--mock"
set "LLM_MODE=Offline Mock Tactical Planner [no API key required]"
if defined OPENAI_API_KEY (
    set "LLM_ARGS=--provider openai"
    set "LLM_MODE=Live OpenAI API [OPENAI_API_KEY detected]"
)
if defined GEMINI_API_KEY (
    set "LLM_ARGS=--provider gemini"
    set "LLM_MODE=Live Gemini API [GEMINI_API_KEY detected]"
)
if defined DEEPSEEK_API_KEY (
    set "LLM_ARGS=--provider deepseek"
    set "LLM_MODE=Live DeepSeek API [DEEPSEEK_API_KEY detected]"
)

echo [TankTrouble LLM Arena] Target dir: %CARGO_TARGET_DIR%
echo [TankTrouble LLM Arena] Planner mode: %LLM_MODE%
echo [TankTrouble LLM Arena] Building release tank_debug_app binary...
cargo build --release -p tank_debug_app
if errorlevel 1 (
    echo.
    echo [ERROR] Build failed. Press any key to exit.
    pause >nul
    exit /b 1
)

set "APP_EXE=%CARGO_TARGET_DIR%\release\tank_debug_app.exe"
echo [TankTrouble LLM Arena] Launching 120Hz match with overhead labels and CoT thought bubbles...
echo [Tip] Press F6 to switch visual themes, V for Super Overlay, L to toggle labels.
"%APP_EXE%" --120hz --labels ^
  --seat "bot:%PY_CMD% tools\llm_agent_bridge.py %LLM_ARGS%@red" ^
  --seat "laika@blue" %*
if errorlevel 1 pause
endlocal
