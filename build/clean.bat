@echo off
setlocal EnableExtensions
cd /d "%~dp0.."

if not exist "main.py" (
    echo ERROR: main.py was not found. Run this script from the project folder.
    endlocal
    exit /b 1
)

echo Cleaning temporary build outputs...
if exist ".build" (
    rmdir /s /q ".build"
    if errorlevel 1 (
        echo ERROR: Could not remove .build. Close any program that uses it and try again.
        endlocal
        exit /b 1
    )
)
if exist "dist" (
    rmdir /s /q "dist"
    if errorlevel 1 (
        echo ERROR: Could not remove dist. Close VILLADION or any program that uses it and try again.
        endlocal
        exit /b 1
    )
)
for /d /r %%D in (__pycache__) do @if exist "%%D" rmdir /s /q "%%D"

echo Clean complete.
echo Removed: .build, dist and __pycache__ folders.
echo Kept: source files, .venv, and all user data outside this folder.
endlocal
exit /b 0
