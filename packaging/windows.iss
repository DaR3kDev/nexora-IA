; Instalador de Windows (Inno Setup). Se instala para el usuario, sin permisos de administrador:
; así la app puede reemplazarse a sí misma al actualizarse.
; iscc /DVersion=0.2.0 packaging\windows.iss
[Setup]
AppId=NexoraIA
AppName=Nexora IA
AppVersion={#Version}
AppPublisher=Nexora IA
DefaultDirName={localappdata}\Programs\NexoraIA
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\nexora.ico
UninstallDisplayIcon={app}\NexoraIA.exe
OutputDir=..\dist
OutputBaseFilename=NexoraIA-instalador-windows-x86_64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "escritorio"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\NexoraIA.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Nexora IA"; Filename: "{app}\NexoraIA.exe"
Name: "{autodesktop}\Nexora IA"; Filename: "{app}\NexoraIA.exe"; Tasks: escritorio

[Run]
Filename: "{app}\NexoraIA.exe"; Description: "{cm:LaunchProgram,Nexora IA}"; Flags: nowait postinstall skipifsilent

; Lo que deja una actualización. Los ajustes, modelos y clips no se tocan.
[UninstallDelete]
Type: files; Name: "{app}\NexoraIA.old.exe"
