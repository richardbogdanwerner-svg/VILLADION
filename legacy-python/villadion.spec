# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller spec for VILLADION 1.0.0 (Windows, one-folder build).

Build on Windows from the project folder:
    pyinstaller --noconfirm --clean --distpath dist --workpath .build\\pyinstaller villadion.spec

The result is:
    dist\\VILLADION\\VILLADION.exe
    dist\\VILLADION\\_internal\\        Python, PySide6, OpenCV, NumPy and other libraries
    dist\\VILLADION\\assets\\           Icons and installer artwork (copied beside the exe)

PyAutoGUI, pynput, OpenCV and Pillow are imported lazily by the source, so their
modules are listed as hidden imports. The built-in PyInstaller hooks collect the
PySide6 plugins and the OpenCV binaries and data files.
"""

import os
import sys

from PyInstaller.utils.hooks import collect_submodules

PROJECT_ROOT = os.path.abspath(SPECPATH)
ASSETS_DIR = os.path.join(PROJECT_ROOT, "assets")
APP_ICON = os.path.join(ASSETS_DIR, "app.ico")
VERSION_FILE = os.path.join(PROJECT_ROOT, "assets", "version_info.txt")

hiddenimports = [
    "pyautogui",
    "pyscreeze",
    "pytweening",
    "mouseinfo",
    "pygetwindow",
    "PIL.Image",
    "PIL.ImageGrab",
    "cv2",
    "numpy",
    "psutil",
]

if sys.platform.startswith("win"):
    hiddenimports += [
        "pynput.keyboard._win32",
        "pynput.mouse._win32",
        "pynput._util.win32",
        "pynput._util.win32_vks",
    ]
elif sys.platform == "darwin":
    hiddenimports += [
        "pynput.keyboard._darwin",
        "pynput.mouse._darwin",
        "pynput._util.darwin",
        "pynput._util.darwin_vks",
    ]
else:
    hiddenimports += collect_submodules("pynput")

a = Analysis(
    ["main.py"],
    pathex=[],
    binaries=[],
    datas=[
        (ASSETS_DIR, "assets"),
    ],
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=[
        "tkinter",
        "PySide6.QtWebEngineCore",
        "PySide6.QtWebEngineWidgets",
        "PySide6.QtWebEngineQuick",
    ],
    noarchive=False,
)

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    [],
    exclude_binaries=True,
    name="VILLADION",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,
    upx_exclude=[],
    runtime_tmpdir=None,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    icon=APP_ICON,
    version=VERSION_FILE,
)

coll = COLLECT(
    exe,
    a.binaries,
    a.datas,
    strip=False,
    upx=False,
    upx_exclude=[],
    name="VILLADION",
)
