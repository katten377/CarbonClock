#ifndef AppVer
  #define AppVer "1.0.3"
#endif
#ifndef Payload
  #define Payload "..\out\CarbonClock-" + AppVer + "-win-x64"
#endif
[Setup]
AppId=dev.katten377.carbonclock
AppName=CarbonClock
AppVersion={#AppVer}
VersionInfoVersion={#AppVer}.0
AppPublisher=katten377
AppPublisherURL=https://github.com/katten377/CarbonClock
AppUpdatesURL=https://github.com/katten377/CarbonClock/releases
DefaultDirName={localappdata}\Programs\CarbonClock
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
DisableDirPage=yes
OutputDir=..\out
OutputBaseFilename=CarbonClock-{#AppVer}-win-x64-setup
SetupIconFile=..\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\CarbonClock.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Excludes: "*.zip,*.7z,*.rar"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\CarbonClock"; Filename: "{app}\CarbonClock.exe"
Name: "{userdesktop}\CarbonClock"; Filename: "{app}\CarbonClock.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\CarbonClock.exe"; Description: "{cm:LaunchProgram,CarbonClock}"; Flags: nowait postinstall skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

function StartupCommand: String;
begin
  Result := ExpandConstant('"{app}\CarbonClock.exe" --tray');
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Previous: String;
begin
  if (CurStep = ssPostInstall) and RegQueryStringValue(HKCU, RunKey, 'CarbonClock', Previous) then
    if Pos('\carbonclock.exe" --tray', Lowercase(Previous)) > 0 then
      RegWriteStringValue(HKCU, RunKey, 'CarbonClock', StartupCommand);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Previous: String;
begin
  if (CurUninstallStep = usUninstall) and RegQueryStringValue(HKCU, RunKey, 'CarbonClock', Previous) then
    if CompareText(Previous, StartupCommand) = 0 then
      RegDeleteValue(HKCU, RunKey, 'CarbonClock');
end;
