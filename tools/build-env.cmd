@echo off
cd /d "%~dp0.."
if exist ".local\cargo\bin\cargo.exe" (
  set "CARGO_HOME=%CD%\.local\cargo"
  set "RUSTUP_HOME=%CD%\.local\rustup"
  set "PATH=%CD%\.local\cargo\bin;%PATH%"
)
if not exist ".local\tmp" mkdir ".local\tmp"
set "TEMP=%CD%\.local\tmp"
set "TMP=%TEMP%"
if exist "D:\MSVC26\VC\Auxiliary\Build\vcvars64.bat" call "D:\MSVC26\VC\Auxiliary\Build\vcvars64.bat" >nul
cd src-tauri
cargo %*
