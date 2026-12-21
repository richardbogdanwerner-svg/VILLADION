@echo off
setlocal EnableExtensions
cd /d "%~dp0"

cargo build --release --workspace
if errorlevel 1 (
    echo ERROR: Rust build failed.
    exit /b 1
)

set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not exist "%ISCC%" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not exist "%ISCC%" (
    echo ERROR: Inno Setup 6 was not found.
    echo Install it from https://jrsoftware.org/isinfo.php
    exit /b 1
)

"%ISCC%" "installer\villadion_installer.iss"
if errorlevel 1 (
    echo ERROR: Installer build failed.
    exit /b 1
)

echo Installer created: dist\VILLADION_Setup_x64.exe
endlocal
exit /b 0