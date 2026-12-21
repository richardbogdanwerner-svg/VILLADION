; VILLADION installer script for Inno Setup 6.3 or newer (64-bit Windows 10/11).
;
; Build the release binary first:
;   cargo build --release --workspace
; Then build the installer:
;   iscc installer\villadion_installer.iss
;
; Output: dist\VILLADION_Setup_x64.exe

#define MyAppName "VILLADION"
#define MyAppVersion "3.0.0"
#define MyAppPublisher "VILLADION"
#define MyAppExeName "villadion.exe"
#define MyAppId "{{8F3C2D71-6A4B-4E9D-BC25-7E1A9D4F6C38}"

[Setup]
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
SetupIconFile=..\assets\villadion.ico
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
VersionInfoProductVersion=3.0.0.0
VersionInfoProductTextVersion={#MyAppVersion}
VersionInfoTextVersion={#MyAppVersion}
VersionInfoVersion=3.0.0.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\villadion.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\VILLADION\VILLADION"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Comment: "VILLADION"
Name: "{autoprograms}\VILLADION\Uninstall VILLADION"; Filename: "{uninstallexe}"; Comment: "Remove VILLADION"
Name: "{autodesktop}\VILLADION"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon; Comment: "VILLADION"

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,VILLADION}"; Flags: nowait postinstall skipifsilent

; User data stays in %APPDATA%\VILLADION and is not removed by the uninstaller.