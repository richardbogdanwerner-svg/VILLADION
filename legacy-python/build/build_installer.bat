@echo off
setlocal EnableExtensions
cd /d "%~dp0.."

echo ============================================
echo  VILLADION - build Windows installer
echo ============================================

if not exist "installer\villadion_installer.iss" (
    echo ERROR: installer\villadion_installer.iss was not found.
    goto :fail
)
if not exist "dist\VILLADION\VILLADION.exe" (
    echo ERROR: dist\VILLADION\VILLADION.exe was not found. Run build\build_exe.bat first.
    goto :fail
)
if not exist "dist\VILLADION\_internal" (
    echo ERROR: dist\VILLADION\_internal was not found. Run build\build_exe.bat first.
    goto :fail
)
if not exist "assets\app.ico" (
    echo ERROR: assets\app.ico was not found. Run: python tools\generate_brand_assets.py
    goto :fail
)
if not exist "assets\installer_wizard.bmp" (
    echo ERROR: assets\installer_wizard.bmp was not found. Run: python tools\generate_brand_assets.py
    goto :fail
)
if not exist "assets\installer_wizard_small.bmp" (
    echo ERROR: assets\installer_wizard_small.bmp was not found. Run: python tools\generate_brand_assets.py
    goto :fail
)

set "ISCC="
for /f "delims=" %%I in ('where ISCC.exe 2^>nul') do if not defined ISCC set "ISCC=%%I"
if not defined ISCC if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not defined ISCC if exist "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not defined ISCC (
    echo ERROR: Inno Setup 6.3 or newer was not found.
    echo Install it from https://jrsoftware.org/isdl.php and run this script again.
    goto :fail
)

if exist "dist\VILLADION_Setup_x64.exe" (
    del /q "dist\VILLADION_Setup_x64.exe"
    if errorlevel 1 (
        echo ERROR: Could not remove the old installer. Close any program that uses it and try again.
        goto :fail
    )
)

echo Compiling installer with Inno Setup...
"%ISCC%" "installer\villadion_installer.iss"
if errorlevel 1 (
    echo ERROR: Inno Setup reported an error. Read the messages above.
    goto :fail
)

if not exist "dist\VILLADION_Setup_x64.exe" (
    echo ERROR: Inno Setup finished but dist\VILLADION_Setup_x64.exe was not created.
    goto :fail
)

echo.
echo BUILD SUCCESS
echo   Installer: dist\VILLADION_Setup_x64.exe
echo   Source:    dist\VILLADION\VILLADION.exe
endlocal
exit /b 0

:fail
echo.
echo BUILD FAILED: the installer was not built.
endlocal
exit /b 1
