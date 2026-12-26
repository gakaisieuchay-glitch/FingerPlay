@echo off
cd /d "%~dp0"
fingerplay.exe --preset fps
if errorlevel 1 pause
