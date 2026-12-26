@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
  echo Chua cai Rust. Tai rustup-init.exe tai https://rustup.rs , cai xong mo lai cua so nay.
  echo Rust can "Visual Studio Build Tools" (C++). rustup se huong dan cai.
  pause
  exit /b 1
)
echo Dang chay kiem thu...
cargo test --locked --release
if errorlevel 1 (
  echo.
  echo KIEM THU THAT BAI. Chup man hinh loi tren va gui lai.
  pause
  exit /b 1
)
echo Dang bien dich (lan dau mat vai phut)...
cargo build --locked --release
if errorlevel 1 (
  echo.
  echo BIEN DICH LOI. Chup man hinh loi tren va gui lai.
  pause
  exit /b 1
)
if not exist dist mkdir dist
copy /y target\release\fingerplay.exe dist\fingerplay.exe >nul
copy /y scripts\*.bat dist\ >nul
copy /y LICENSE dist\LICENSE >nul
copy /y NOTICE dist\NOTICE >nul
echo.
echo XONG: %cd%\dist\fingerplay.exe
echo Hay copy TOAN BO thu muc dist vao thu muc scrcpy (noi co adb.exe), roi bam doi vao chay-*.bat
pause
