; Derleme: iscc /DSurum=0.9.0 windows\turna.iss
[Setup]
AppId={{6C0D3C5B-1F0B-4C7E-9B57-7C1C5B8E2D41}
AppName=Turna
AppVersion={#Surum}
AppPublisher=Padros
AppPublisherURL=https://github.com/Padrosum/turna
DefaultDirName={localappdata}\Programs\Turna
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
LicenseFile=..\LICENSE
SetupIconFile=turna.ico
UninstallDisplayIcon={app}\turna.exe
OutputDir=..\dist
OutputBaseFilename=Turna-windows-x86_64-kurulum
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\turna.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Turna"; Filename: "{app}\turna.exe"; AppUserModelID: "dev.padros.turna"
Name: "{autodesktop}\Turna"; Filename: "{app}\turna.exe"; AppUserModelID: "dev.padros.turna"; Tasks: desktopicon

[Run]
Filename: "{app}\turna.exe"; Description: "{cm:LaunchProgram,Turna}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\turna.exe"; Parameters: "--quit"; RunOnceId: "Kapat"

[UninstallDelete]
Type: files; Name: "{app}\turna.eski.exe"

[Code]
// Açık olan Turna kapanmadan dosyası değiştirilemez.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\turna.exe')) then
  begin
    Exec(ExpandConstant('{app}\turna.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(1500);
  end;
  Result := '';
end;
