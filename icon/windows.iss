#ifndef AppVersion
  #error AppVersion must come from Cargo.toml
#endif

[Setup]
AppId={{D3CB32E9-A3C9-4718-9710-B8C76084AA75}
AppName=Recon
AppVersion={#AppVersion}
AppPublisher=Vozenio
AppPublisherURL=https://recon.vozen.io
AppSupportURL=https://github.com/Vozenio/recon/issues
DefaultDirName={localappdata}\Programs\Recon
DefaultGroupName=Recon
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\target\windows-dist
OutputBaseFilename=Recon-{#AppVersion}-windows-x64-setup
SetupIconFile=Recon.ico
UninstallDisplayIcon={app}\recon.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "..\target\windows-package\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Recon"; Filename: "{app}\recon.exe"
Name: "{autodesktop}\Recon"; Filename: "{app}\recon.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\recon.exe"; Description: "Open Recon"; Flags: nowait postinstall skipifsilent
