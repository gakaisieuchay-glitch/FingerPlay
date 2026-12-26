@echo off
cd /d "%~dp0"
fingerplay.exe --preset moba
if errorlevel 1 pause
