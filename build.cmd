@echo off
setlocal
rem  Build a portable single-file exe (static CRT, embedded renderer assets).
rem  Requires: tools/mingw64 (bundled gcc) + rustup toolchain; runtime needs only java.
set "HERE=%~dp0"
set "HERE=%HERE:~0,-1%"
cd /d "%HERE%"
if errorlevel 1 exit /b 1
set "PATH=%HERE%\tools\mingw64\bin;%USERPROFILE%\.cargo\bin;%PATH%"
if not exist "%HERE%\target\tmp" mkdir "%HERE%\target\tmp"
set "TMP=%HERE%\target\tmp"
set "TEMP=%HERE%\target\tmp"
set "RUSTFLAGS=-C target-feature=+crt-static"
cargo build --release --offline
if errorlevel 1 exit /b 1
echo.
echo   exe: %HERE%\target\release\pearl-tnt-calculator.exe
endlocal
