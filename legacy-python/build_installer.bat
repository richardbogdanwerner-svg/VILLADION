@echo off
setlocal EnableExtensions
cd /d "%~dp0"

call "%~dp0build\build_installer.bat"
if errorlevel 1 (
    echo ERROR: Installer build failed.
    exit /b 1
)
endlocal
exit /b 0
