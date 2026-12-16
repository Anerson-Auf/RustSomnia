[Setup]
AppId={{70617179-0C61-48B7-B2AB-D1D99C23BB5B}
AppName=Rustsomnia
AppVersion={#Version}
AppPublisher=Anerson-Auf
AppPublisherURL=https://github.com/Anerson-Auf/Rustsomnia
DefaultDirName={localappdata}\Programs\Rustsomnia
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
DisableDirPage=auto
UninstallDisplayIcon={app}\Rustsomnia.exe
SetupIconFile=..\..\assets\rustsomnia.ico
OutputDir=..\..\target\installer
OutputBaseFilename=Rustsomnia-{#Version}-windows-x64-setup
Compression=lzma2
WizardStyle=modern
CloseApplications=no
RestartApplications=no
AppMutex=Local\Rustsomnia.Desktop.70617179

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Binary}"; DestDir: "{app}"; DestName: "Rustsomnia.exe"; Flags: ignoreversion
Source: "{#PublicKey}"; DestDir: "{app}"; DestName: "update-key.der"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Rustsomnia"; Filename: "{app}\Rustsomnia.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\Rustsomnia"; Filename: "{app}\Rustsomnia.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\Rustsomnia.exe"; Description: "Launch Rustsomnia"; Flags: postinstall nowait skipifsilent
Filename: "{app}\Rustsomnia.exe"; Flags: nowait; Check: IsUpdate

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:RUSTSOMNIAUPDATE|0}') = '1';
end;

function InitializeSetup: Boolean;
var I: Integer;
begin
  Result := True;
  if IsUpdate then
    for I := 1 to 150 do begin
      if not CheckForMutexes('Local\Rustsomnia.Desktop.70617179') then Exit;
      Sleep(100);
    end;
end;
