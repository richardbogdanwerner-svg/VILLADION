@echo off
setlocal EnableExtensions
cd /d "%~dp0.."

echo ============================================
echo  VILLADION - build application folder
echo ============================================

if not exist "main.py" (
    echo ERROR: main.py was not found. Run this script from the project folder.
    goto :fail
)
if not exist "villadion.spec" (
    echo ERROR: villadion.spec was not found.
    goto :fail
)
if not exist "assets\app.ico" (
    echo ERROR: assets\app.ico was not found. Run: python tools\generate_brand_assets.py
    goto :fail
)
if not exist "assets\version_info.txt" (
    echo ERROR: assets\version_info.txt was not found.
    goto :fail
)

set "VENV_PY=.venv\Scripts\python.exe"

if not exist "%VENV_PY%" (
    echo Creating virtual environment with Python 3.11...
    py -3.11 -m venv .venv 2>nul
    if errorlevel 1 (
        python -m venv .venv
        if errorlevel 1 (
            echo ERROR: Python 3.11 or newer was not found. Install it from https://www.python.org/downloads/
            goto :fail
        )
    )
)
if not exist "%VENV_PY%" (
    echo ERROR: The virtual environment was not created: %VENV_PY% is missing.
    goto :fail
)

"%VENV_PY%" -c "import sys; raise SystemExit(0 if sys.version_info >= (3, 11) else 1)"
if errorlevel 1 (
    echo ERROR: Python 3.11 or newer is required. Delete .venv and run this script again with Python 3.11+.
    goto :fail
)

echo Checking build dependencies...
"%VENV_PY%" -m pip install --upgrade pip
if errorlevel 1 (
    echo ERROR: Could not upgrade pip. Check your network connection.
    goto :fail
)
"%VENV_PY%" -m pip install -r requirements-build.txt
if errorlevel 1 (
    echo ERROR: Could not install the build dependencies from requirements-build.txt.
    goto :fail
)
"%VENV_PY%" -m PyInstaller --version >nul 2>&1
if errorlevel 1 (
    echo ERROR: PyInstaller is not available in .venv after installing the requirements.
    goto :fail
)
"%VENV_PY%" -c "import PySide6, cv2, numpy, PIL, pyautogui" >nul 2>&1
if errorlevel 1 (
    echo ERROR: A runtime dependency is missing from .venv. Run this script again.
    goto :fail
)

echo Cleaning previous build outputs safely...
if exist ".build\pyinstaller" (
    rmdir /s /q ".build\pyinstaller"
    if errorlevel 1 (
        echo ERROR: Could not clean .build\pyinstaller. Close any program that uses it and try again.
        goto :fail
    )
)
if exist "dist\VILLADION" (
    rmdir /s /q "dist\VILLADION"
    if errorlevel 1 (
        echo ERROR: Could not remove dist\VILLADION. Close VILLADION and try again.
        goto :fail
    )
)
if exist "dist\VILLADION_Setup_x64.exe" (
    del /q "dist\VILLADION_Setup_x64.exe"
    if errorlevel 1 (
        echo ERROR: Could not remove the old installer in dist. Close any program that uses it and try again.
        goto :fail
    )
)

echo Building VILLADION.exe folder with PyInstaller...
"%VENV_PY%" -m PyInstaller --noconfirm --clean --distpath "dist" --workpath ".build\pyinstaller" "villadion.spec"
if errorlevel 1 (
    echo ERROR: PyInstaller failed. Read the messages above.
    goto :fail
)

if not exist "dist\VILLADION\VILLADION.exe" (
    echo ERROR: PyInstaller finished but dist\VILLADION\VILLADION.exe was not created.
    goto :fail
)
if not exist "dist\VILLADION\_internal" (
    echo ERROR: dist\VILLADION\_internal was not created.
    goto :fail
)

echo Copying assets beside the executable...
xcopy "assets" "dist\VILLADION\assets\" /E /I /Y >nul
if errorlevel 1 (
    echo ERROR: Could not copy the assets folder into dist\VILLADION\assets.
    goto :fail
)
if not exist "dist\VILLADION\assets\app.ico" (
    echo ERROR: dist\VILLADION\assets\app.ico is missing after the copy.
    goto :fail
)

echo.
echo BUILD SUCCESS
echo   Executable: dist\VILLADION\VILLADION.exe
echo   Libraries:  dist\VILLADION\_internal\
echo   Assets:     dist\VILLADION\assets\
echo.
echo To build the installer next, run: build\build_installer.bat
endlocal
exit /b 0

:fail
echo.
echo BUILD FAILED: the application folder was not built.
endlocal
exit /b 1
