; Inno Setup 6 script. Build typev first: cargo build --release

#define Exe "..\target\release\typev.exe"
#define Version GetVersionNumbersString(Exe)

[Setup]
AppId={{6F0B3C52-7C1E-4B7E-9B1D-2E6A4C0D9A71}
AppName=typev
AppVersion={#Copy(Version, 1, RPos(".", Version) - 1)}
AppPublisher=Phuc To
VersionInfoVersion={#Version}
DefaultDirName={autopf}\typev
DisableProgramGroupPage=yes
DisableDirPage=auto
; Installs for the current user, so updates never need administrator rights.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE
SetupIconFile=..\assets\typev.ico
UninstallDisplayIcon={app}\typev.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=typev-setup
; PrepareToInstall below closes typev itself.
CloseApplications=no

[Tasks]
Name: startup; Description: "Start typev when I sign in to Windows"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\typev"; Filename: "{app}\typev.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "typev"; ValueData: """{app}\typev.exe"""; Tasks: startup; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "typev"; Tasks: not startup; Flags: deletevalue

[Run]
Filename: "{app}\typev.exe"; Description: "Start typev"; Flags: nowait postinstall skipifsilent
; Updates run silently and must bring typev back.
Filename: "{app}\typev.exe"; Flags: nowait; Check: WizardSilent

[UninstallRun]
Filename: "{app}\typev.exe"; Parameters: "--quit"; RunOnceId: "QuitTypev"

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\typev-update"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  ExtractTemporaryFile('typev.exe');
  if not Exec(ExpandConstant('{tmp}\typev.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Result := 'Could not close the running typev: ' + SysErrorMessage(Code);
end;
