#define AppName "Lunareth"
#define AppVersion "0.2.0"
#define AppPublisher "Lunareth"

[Setup]
AppId={{B498E7A2-3ACB-4E3F-80E0-AB7B8A48A5C6}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={localappdata}\Programs\Lunareth
DefaultGroupName=Lunareth
DisableProgramGroupPage=yes
DisableWelcomePage=yes
DisableReadyMemo=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Lunareth-Setup
SetupIconFile=..\assets\brand\lunareth_app.ico
UninstallDisplayIcon={app}\lunareth-mint.ico
WizardStyle=modern
MinVersion=10.0.17763
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
CloseApplicationsFilter=*.exe
RestartApplications=no
SetupLogging=yes
Uninstallable=yes
VersionInfoDescription=Lunareth Setup
VersionInfoProductName=Lunareth
VersionInfoProductVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startup"; Description: "Start Lunareth automatically with Windows"; Flags: unchecked

[Files]
Source: "..\dist\Lunareth-Release\lunareth-daemon.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\Lunareth-Release\lunareth-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\Lunareth-Release\lunareth-mint.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\Lunareth-Release\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\Lunareth-Release\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\tools\dxc\dxc.exe"
Type: files; Name: "{app}\tools\dxc\dxcompiler.dll"
Type: files; Name: "{app}\tools\dxc\LICENCE-MIT.txt"
Type: files; Name: "{app}\tools\dxc\LICENSE-LLVM.txt"
Type: files; Name: "{app}\tools\dxc\LICENSE-MS.txt"
Type: files; Name: "{app}\tools\dxc\LICENSE.TXT"
Type: files; Name: "{app}\tools\dxc\ThirdPartyNotices.txt"
Type: files; Name: "{app}\shaders\examples\anime_multiverse.hlsl"
Type: files; Name: "{app}\shaders\examples\anime_multiverse.spv"
Type: files; Name: "{app}\shaders\examples\nebula_drift.hlsl"
Type: files; Name: "{app}\shaders\examples\nebula_drift.spv"
Type: files; Name: "{app}\shaders\examples\synthwave_grid.hlsl"
Type: files; Name: "{app}\shaders\examples\synthwave_grid.spv"

[Icons]
Name: "{autoprograms}\Lunareth"; Filename: "{app}\lunareth-studio.exe"; WorkingDir: "{app}"; IconFilename: "{app}\lunareth-mint.ico"; IconIndex: 0
Name: "{autodesktop}\Lunareth"; Filename: "{app}\lunareth-studio.exe"; WorkingDir: "{app}"; IconFilename: "{app}\lunareth-mint.ico"; IconIndex: 0; Check: ShouldCreateDesktopIcon

[Run]
Filename: "{app}\lunareth-daemon.exe"; Parameters: "--enable-startup"; Tasks: startup; Flags: runhidden waituntilterminated; Check: ShouldConfigureStartup
Filename: "{app}\lunareth-daemon.exe"; WorkingDir: "{app}"; Flags: nowait skipifnotsilent; Check: ShouldRelaunchStudio
Filename: "{app}\lunareth-studio.exe"; Description: "Launch Lunareth"; WorkingDir: "{app}"; Flags: postinstall nowait skipifsilent
Filename: "{app}\lunareth-studio.exe"; WorkingDir: "{app}"; Flags: nowait; Check: ShouldRelaunchStudio

[UninstallRun]
Filename: "{app}\lunareth-daemon.exe"; Parameters: "--exit"; RunOnceId: "StopLunarethDaemon"; Flags: runhidden waituntilterminated
Filename: "{app}\lunareth-daemon.exe"; Parameters: "--disable-startup"; RunOnceId: "RemoveLunarethStartup"; Flags: runhidden waituntilterminated

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\Lunareth\playback-cache"

[Code]
function ShouldCreateDesktopIcon(): Boolean;
begin
  { Refresh the existing desktop shortcut on upgrade without creating one
    for users who opted out and do not have one. }
  Result := WizardIsTaskSelected('desktopicon') or
    FileExists(ExpandConstant('{autodesktop}\Lunareth.lnk'));
end;

function ShouldRelaunchStudio(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCHSTUDIO|0}') = '1';
end;

function ShouldConfigureStartup(): Boolean;
begin
  Result := not ShouldRelaunchStudio();
end;

const
  WM_CLOSE = $0010;

procedure StopLunarethProcesses();
var
  DaemonPath: string;
  StudioHwnd: HWND;
  ResultCode: Integer;
  Attempts: Integer;
begin
  DaemonPath := ExpandConstant('{app}\lunareth-daemon.exe');
  StudioHwnd := FindWindowByWindowName('Lunareth');
  if StudioHwnd <> 0 then
    PostMessage(StudioHwnd, WM_CLOSE, 0, 0);

  Attempts := 0;
  while (Attempts < 20) and CheckForMutexes('Local\LunarethStudio') do
  begin
    Sleep(250);
    Inc(Attempts);
  end;
  if CheckForMutexes('Local\LunarethDaemon') and FileExists(DaemonPath) then
    Exec(DaemonPath, '--exit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Attempts := 0;
  while (Attempts < 10) and (CheckForMutexes('Local\LunarethDaemon,Local\LunarethStudio') or (FindWindowByWindowName('Lunareth') <> 0)) do
  begin
    Sleep(500);
    Inc(Attempts);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  DataDir, SettingsPath, BackupDir, BackupPath, BackupBase: String;
  Suffix: Integer;
begin
  StopLunarethProcesses();
  Result := '';
  if CheckForMutexes('Local\LunarethDaemon,Local\LunarethStudio') then
  begin
    Result := 'Close Lunareth Studio and exit the tray icon before updating.';
    Exit;
  end;
  DataDir := GetEnv('LUNARETH_CONFIG_DIR');
  if DataDir = '' then DataDir := ExpandConstant('{userappdata}\Lunareth');
  SettingsPath := DataDir + '\config.json';
  if FileExists(SettingsPath) then
  begin
    BackupDir := DataDir + '\update-backups';
    if not ForceDirectories(BackupDir) then
    begin
      Result := 'Could not create the settings backup directory. Update cancelled.';
      Exit;
    end;
    BackupBase := BackupDir + '\config-' + GetDateTimeString('yyyymmdd-hhnnss', '-', '-');
    BackupPath := BackupBase + '.json';
    Suffix := 1;
    while FileExists(BackupPath) do
    begin
      BackupPath := BackupBase + '-' + IntToStr(Suffix) + '.json';
      Inc(Suffix);
    end;
    if not FileCopy(SettingsPath, BackupPath, True) then
      Result := 'Could not back up Lunareth settings. Update cancelled; please retry.';
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    StopLunarethProcesses();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    StopLunarethProcesses();
end;
