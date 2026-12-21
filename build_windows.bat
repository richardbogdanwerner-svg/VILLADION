@echo off
setlocal EnableExtensions
cd /d "%~dp0"

echo ============================================
echo  VILLADION - clean one-step Windows build
echo ============================================

call "%~dp0build\clean.bat"
if errorlevel 1 (
    echo ERROR: Clean step failed.
    exit /b 1
)

call "%~dp0build\build_exe.bat"
if errorlevel 1 (
    echo ERROR: Executable build failed.
    exit /b 1
)

call "%~dp0build\build_installer.bat"
if errorlevel 1 (
    echo ERROR: Installer build failed.
    exit /b 1
)

echo.
echo ALL BUILDS SUCCEEDED
echo   Executable: dist\VILLADION\VILLADION.exe
echo   Installer:  dist\VILLADION_Setup_x64.exe
echo.
echo User data is stored in %%APPDATA%%\VILLADION after installation.
endlocal
exit /b 0
