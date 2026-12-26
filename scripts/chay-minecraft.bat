@echo off
cd /d "%~dp0"
fingerplay.exe --preset minecraft
if errorlevel 1 pause
