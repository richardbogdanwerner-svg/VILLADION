; VILLADION installer script for Inno Setup 6.3 or newer (64-bit Windows 10/11).
;
; Build the application folder first:
;   build\build_exe.bat
; Then build the installer:
;   build\build_installer.bat
;
; Output: ..\dist\VILLADION_Setup_x64.exe
; Installs from: ..\dist\VILLADION\*  (VILLADION.exe, _internal\, assets\)

#define MyAppName "VILLADION"
#define MyAppVersion "1.0.0"
#define MyAppPublisher "VILLADION"
#define MyAppExeName "VILLADION.exe"
#define MyAppId "{{8F3C2D71-6A4B-4E9D-BC25-7E1A9D4F6C38}"

[Setup]
; One stable AppId for all releases. Inno Setup uses it to detect an existing
; installation and upgrade it in place, so Add/Remove Programs never shows two
; VILLADION entries.
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppCopyright=Copyright (C) 2026 {#MyAppPublisher}
DefaultDirName={autopf}\VILLADION
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
DisableDirPage=no
DisableWelcomePage=no
UsePreviousAppDir=yes
UsePreviousGroup=yes
UsePreviousTasks=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=VILLADION_Setup_x64
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
Uninstallable=yes
CreateUninstallRegKey=yes
WizardStyle=modern
WizardImageFile=..\assets\installer_wizard.bmp
WizardSmallImageFile=..\assets\installer_wizard_small.bmp
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription=VILLADION Setup
VersionInfoCopyright=Copyright (C) 2026 {#MyAppPublisher}
VersionInfoOriginalFileName=VILLADION_Setup_x64.exe
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion=1.0.0.0
VersionInfoProductTextVersion={#MyAppVersion}
VersionInfoTextVersion={#MyAppVersion}
VersionInfoVersion=1.0.0.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
; Desktop shortcut is optional and selected by default. The Start Menu shortcut is always created.
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
; Remove old bundled program files on upgrade so no stale libraries stay behind.
; User data lives in %APPDATA%\VILLADION and is never touched here.
Type: filesandordirs; Name: "{app}\_internal"
Type: filesandordirs; Name: "{app}\assets"

[Files]
Source: "..\dist\VILLADION\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\VILLADION\VILLADION"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Comment: "VILLADION"
Name: "{autoprograms}\VILLADION\Uninstall VILLADION"; Filename: "{uninstallexe}"; Comment: "Remove VILLADION"
Name: "{autodesktop}\VILLADION"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; Comment: "VILLADION"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,VILLADION}"; Flags: nowait postinstall skipifsilent

; No [UninstallDelete] entry is present on purpose. The uninstaller removes the
; installed program files only. User settings, macros, statistics, templates,
; logs and backups stay in %APPDATA%\VILLADION for the next install or upgrade.
;
; Migration from the earlier FISCH MACRO build:
; There was no Inno Setup installer for that build, so there is no old AppId to
; replace. On first launch VILLADION copies the old %APPDATA%\FischMacro data
; folder into %APPDATA%\VILLADION and leaves the old folder unchanged. No
; installer step deletes old data or old program files. See README.md.
