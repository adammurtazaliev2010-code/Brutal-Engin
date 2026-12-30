; Inno Setup script: builds BrutalEngineSetup.exe from the folder dist_win (made by the CI workflow
; or by build_windows_installer.bat). The installer needs no admin rights and no other downloads.
[Setup]
AppName=Brutal Engine
AppVersion=0.1.0
AppPublisher=Brutal Engine
DefaultDirName={autopf}\Brutal Engine
DefaultGroupName=Brutal Engine
OutputDir=..\installer_out
OutputBaseFilename=BrutalEngineSetup
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=lowest
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
UninstallDisplayName=Brutal Engine

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Ярлыки:"

[Files]
Source: "..\dist_win\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{group}\Brutal Editor"; Filename: "{app}\editor.exe"
Name: "{group}\Удалить Brutal Engine"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Brutal Editor"; Filename: "{app}\editor.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\editor.exe"; Description: "Запустить Brutal Editor"; Flags: nowait postinstall skipifsilent
