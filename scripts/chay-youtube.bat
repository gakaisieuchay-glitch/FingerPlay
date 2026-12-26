@echo off
cd /d "%~dp0"
fingerplay.exe --preset touch
if errorlevel 1 pause
