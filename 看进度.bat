@echo off
rem One page for every training run on this computer. Keep this window open to keep it updating.
cd /d "%~dp0"
set "ARENA="
for /d %%D in (*) do if exist "%%D\bin\tank_arena.exe" set "ARENA=%%D\bin\tank_arena.exe"
if not defined ARENA (
  echo tank_arena.exe not found in the folders next to this file.
  pause
  exit /b 1
)
"%ARENA%" overview --watch --open
pause
