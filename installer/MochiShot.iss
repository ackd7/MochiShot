; MochiShot Windows x64 installer

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

#ifndef SourceExe
  #define SourceExe "..\target\release\MochiShot.exe"
#endif

#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

#ifndef OutputBaseFilename
  #define OutputBaseFilename "MochiShot-win-x64-setup"
#endif

[Setup]
AppId={{C44D8E65-5FF1-467A-B585-FB67983D6715}
AppName=MochiShot
AppVersion={#AppVersion}
AppVerName=MochiShot {#AppVersion}
AppPublisher=MochiShot
AppPublisherURL=https://github.com/ackd7/MochiShot
AppSupportURL=https://github.com/ackd7/MochiShot/issues
AppUpdatesURL=https://github.com/ackd7/MochiShot/releases
DefaultDirName={autopf}\MochiShot
DefaultGroupName=MochiShot
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\res\app.ico
UninstallDisplayIcon={app}\MochiShot.exe
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
AppMutex=Local\MochiShot_SingleInstance_Mutex
VersionInfoVersion={#GetFileVersion(SourceExe)}
VersionInfoProductVersion={#GetFileVersion(SourceExe)}

[Languages]
Name: "chinesesimplified"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
chinesesimplified.CreateDesktopIcon=创建桌面快捷方式
chinesesimplified.AdditionalIcons=附加快捷方式：
chinesesimplified.AutoStart=开机静默自启动
chinesesimplified.LaunchApp=立即启动 MochiShot
chinesesimplified.CloseAppFailed=无法关闭正在运行的 MochiShot。请手动退出后重试。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "{cm:AutoStart}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\MochiShot"; Filename: "{app}\MochiShot.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\MochiShot"; Filename: "{app}\MochiShot.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "MochiShot"; ValueData: """{app}\MochiShot.exe"" --silent"; Tasks: autostart; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "MochiShot"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\MochiShot.exe"; Description: "{cm:LaunchApp}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[Code]
const
  TrayHostClass = 'MochiShot_TrayHost';
  WM_CLOSE = $0010;

function CloseMochiShot: Boolean;
var
  Wnd: HWND;
  Attempt: Integer;
  ResultCode: Integer;
begin
  Wnd := FindWindowByClassName(TrayHostClass);
  if Wnd <> 0 then
  begin
    PostMessage(Wnd, WM_CLOSE, 0, 0);
    for Attempt := 1 to 50 do
    begin
      Sleep(100);
      if FindWindowByClassName(TrayHostClass) = 0 then
        Break;
    end;
  end;

  Exec('taskkill.exe', '/F /IM MochiShot.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  for Attempt := 1 to 20 do
  begin
    Sleep(100);
    if FindWindowByClassName(TrayHostClass) = 0 then
      Break;
  end;

  Result := FindWindowByClassName(TrayHostClass) = 0;
end;

function InitializeSetup: Boolean;
begin
  CloseMochiShot;
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not CloseMochiShot then
    Result := CustomMessage('CloseAppFailed')
  else
    Result := '';
end;

function InitializeUninstall: Boolean;
begin
  CloseMochiShot;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    CloseMochiShot;
end;
