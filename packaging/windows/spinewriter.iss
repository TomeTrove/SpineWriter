; Inno Setup script for the Windows installer.
; Built by the release workflow with ISCC, passing the version and paths:
;   ISCC /DAppVersion=0.1.0 /DSourceDir=<dir with spinewriter.exe> /DOutputDir=<dist dir> spinewriter.iss

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\target\x86_64-pc-windows-msvc\release"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

[Setup]
AppId={{8F2C6B1E-4D7A-4C55-9B1F-5A3E2D7C9A10}
AppName=SpineWriter
AppVersion={#AppVersion}
AppPublisher=SpineWriter contributors
AppPublisherURL=https://github.com/TomeTrove/SpineWriter
DefaultDirName={autopf}\SpineWriter
DefaultGroupName=SpineWriter
DisableProgramGroupPage=yes
LicenseFile=..\..\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename=SpineWriter-{#AppVersion}-windows-x64-setup
SetupIconFile=..\..\assets\dist\icon.ico
UninstallDisplayIcon={app}\spinewriter.exe
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "{#SourceDir}\spinewriter.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\SpineWriter"; Filename: "{app}\spinewriter.exe"
Name: "{autodesktop}\SpineWriter"; Filename: "{app}\spinewriter.exe"; Tasks: desktopicon
