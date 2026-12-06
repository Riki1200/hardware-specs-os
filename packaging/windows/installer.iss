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
AppId={{6B0F7C1E-5D4A-4E0B-9C61-2E8F3A9D7B14}
AppName=Hardware Specs OS
AppVersion={#AppVersion}
AppPublisher=hardware-specs-os
AppPublisherURL=https://github.com/Riki1200/hardware-specs-os
DefaultDirName={autopf}\Hardware Specs OS
DefaultGroupName=Hardware Specs OS
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=hardware-specs-os-{#AppVersion}-windows-x86_64-setup
SetupIconFile=..\..\assets\icons\windows\hardware-specs-os.ico
UninstallDisplayIcon={app}\hardware-specs-os.exe
LicenseFile=..\..\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\hardware-specs-os.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Hardware Specs OS"; Filename: "{app}\hardware-specs-os.exe"
Name: "{autodesktop}\Hardware Specs OS"; Filename: "{app}\hardware-specs-os.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\hardware-specs-os.exe"; Description: "{cm:LaunchProgram,Hardware Specs OS}"; Flags: nowait postinstall skipifsilent
