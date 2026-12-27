#define MyAppName "GNSScope"
#define MyAppId "{7E55EA6F-7385-4B8F-9A0A-72635B0674EC}"
#define MyAppPublisher "GNSScope contributors"
#define MyAppExeName "GNSScope.exe"

#ifndef MyAppVersion
  #error MyAppVersion must be provided with /DMyAppVersion=<version>
#endif
#ifndef MySourceExe
  #error MySourceExe must be provided with /DMySourceExe=<path>
#endif
#ifndef MyOutputDir
  #error MyOutputDir must be provided with /DMyOutputDir=<path>
#endif

[Setup]
AppId={{#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoProductTextVersion={#MyAppVersion}
VersionInfoTextVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir={#MyOutputDir}
OutputBaseFilename=GNSScope-v{#MyAppVersion}-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile=GNSScope.ico
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\{#MyAppExeName}

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "..\..\licenses\*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#MySourceExe}"; DestDir: "{app}"; DestName: "{#MyAppExeName}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Description: "Launch {#MyAppName}"; Flags: nowait postinstall; Check: OfferLaunch

[Code]
const
  BM_CLICK = $00F5;
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#MyAppId}_is1';

var
  AppUpdate, LegacyUpdate, Installed: Boolean;

function OfferLaunch: Boolean;
begin
  { Keep the interactive checkbox and leave ordinary silent deployments closed. }
  Result := not WizardSilent or AppUpdate;
end;

function IsLegacyUpdate: Boolean;
var
  Source, Stage, Version, Dir: String;
  Previous, Target: Int64;
begin
  { Through 0.8.7 the updater ran its verified package without any arguments.
    Require the original staging layout AND a registered pre-fix installation. }
  Source := ExpandConstant('{srcexe}');
  Stage := ExtractFileDir(Source);
  Dir := WizardForm.PrevAppDir;
  Result := (ParamCount = 0) and (Dir <> '') and SameText(Dir, WizardDirValue) and
    SameText(ExtractFileName(Source), 'GNSScope-v{#MyAppVersion}-windows-x86_64-setup.exe') and
    WildcardMatch(ExtractFileName(Stage), '.gnsscope-update-??????') and
    { GetTempDir may contain an 8.3 user name even when the EXE path is long. }
    SameText(GetShortName(ExtractFileDir(Stage)), GetShortName(RemoveBackslashUnlessRoot(GetTempDir))) and
    RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', Version) and
    StrToVersion(Version, Previous) and StrToVersion('{#MyAppVersion}', Target) and
    (Previous <= PackVersionComponents(0, 8, 7, 0)) and (Previous < Target) and
    FileExists(AddBackslash(Dir) + 'unins000.dat') and
    FileExists(AddBackslash(Dir) + '{#MyAppExeName}');
end;

procedure InitializeWizard;
begin
  AppUpdate := WizardSilent and (ExpandConstant('{param:GNSSCOPEUPDATE|0}') = '1');
  LegacyUpdate := IsLegacyUpdate;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := LegacyUpdate and ((PageID = wpSelectTasks) or (PageID = wpFinished));
end;

procedure CurPageChanged(PageID: Integer);
begin
  { Setup always shows Ready for an argument-free launch. Advance only this
    installer's own Ready page once the window can process the command. }
  if LegacyUpdate and (PageID = wpReady) then
    PostMessage(WizardForm.NextButton.Handle, BM_CLICK, 0, 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Attempt: Integer;
  Probe: TFileStream;
begin
  Result := '';
  if not (AppUpdate or LegacyUpdate) then exit;
  { Opening for write without truncation succeeds once the old process exits.
    Never close another session or queue a replacement for the next reboot. }
  for Attempt := 1 to 100 do begin
    try
      Probe := TFileStream.Create(ExpandConstant('{app}\{#MyAppExeName}'), fmOpenWrite or fmShareDenyNone);
      Probe.Free;
      exit;
    except
      Sleep(100);
    end;
  end;
  Result := 'GNSScope.exe is still in use or is not writable.';
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if Step = ssPostInstall then Installed := True;
end;

procedure DeinitializeSetup;
begin
  if AppUpdate and not Installed then
    MsgBox('GNSScope could not install the update. Close other copies, check write access and retry in Settings > Updates.', mbError, MB_OK);
end;
