; The installer for Windows. `script/package.ps1` builds it with Inno Setup 6.
;
; It installs for one user, so it never asks for an administrator. The app goes to
; %LOCALAPPDATA%\Programs\Tars. The notes are in the folder that the user chose, which
; is %LOCALAPPDATA%\Tars unless they wanted another one. Nothing here ever touches it.
;
; To update, run a newer installer over the old version.

#ifndef AppVersion
  #error Build this with script\package.ps1
#endif

[Setup]
; Never change this. Windows would see the next version as another app.
AppId={{4026BFEA-F851-40BE-9FA4-57C6023B8114}
AppName=Tars
AppVersion={#AppVersion}
AppVerName=Tars {#AppVersion}
VersionInfoVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Tars
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10, version 1809.
MinVersion=10.0.17763
OutputDir=..\dist
OutputBaseFilename=Tars-{#AppVersion}-setup
SetupIconFile=..\crates\tars\assets\tars.ico
UninstallDisplayIcon={app}\tars.exe
UninstallDisplayName=Tars
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Put an icon on the desktop"; Flags: unchecked

[Files]
Source: "{#AppFolder}\tars.exe"; DestDir: "{app}"; Flags: ignoreversion
; The drawing window holds the work of others, whose licences ask for this.
Source: "..\crates\tars_ui\drawing\LICENCES.txt"; DestDir: "{app}"; DestName: "Licences of the drawing window.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Tars"; Filename: "{app}\tars.exe"
Name: "{autodesktop}\Tars"; Filename: "{app}\tars.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\tars.exe"; Description: "Open Tars"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_ENDSESSION = $0016;
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{4026BFEA-F851-40BE-9FA4-57C6023B8114}_is1';

{ Tars may run without a window, only beside the clock. It takes this message as
  Windows shutting down: it saves everything and ends. }
function CloseTars: Boolean;
var
  Helper, Asked: HWND;
  Tries: Integer;
begin
  Asked := 0;
  for Tries := 1 to 100 do
  begin
    Helper := FindWindowByClassName('TarsHelper');
    if Helper = 0 then
      Break;
    if Helper <> Asked then
      PostMessage(Helper, WM_ENDSESSION, 1, 0);
    Asked := Helper;
    Sleep(100);
  end;
  { The file is free a moment after the window is gone. }
  if Asked <> 0 then
    Sleep(500);
  Result := FindWindowByClassName('TarsHelper') = 0;
end;

{ An older Tars can't open the notes of a newer one. }
function IsNewerInstalled: Boolean;
var
  Installed: String;
  Theirs, Ours: Int64;
begin
  Result := RegQueryStringValue(HKCU, UninstallKey, 'DisplayVersion', Installed)
    and StrToVersion(Installed, Theirs)
    and StrToVersion('{#AppVersion}', Ours)
    and (ComparePackedVersion(Theirs, Ours) > 0);
end;

function InitializeSetup: Boolean;
begin
  Result := not IsNewerInstalled;
  if not Result then
    SuppressibleMsgBox('A newer version of Tars is already installed. This one can''t open its notes.',
      mbError, MB_OK, IDOK);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if CloseTars then
    Result := ''
  else
    Result := 'Tars is still open. Quit it from its icon beside the clock, then try again.';
end;

function InitializeUninstall: Boolean;
begin
  Result := CloseTars;
  if not Result then
    SuppressibleMsgBox('Tars is still open. Quit it from its icon beside the clock, then try again.',
      mbError, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{localappdata}\Tars')) then
    SuppressibleMsgBox('Tars is gone, but your notes are still there. They are in the folder that you '
      + 'chose for them, or in this one if you never chose:' + #13#10#13#10
      + ExpandConstant('{localappdata}\Tars') + #13#10#13#10
      + 'Its file location.json says which folder it is. Delete the notes yourself if you don''t want '
      + 'them any more.',
      mbInformation, MB_OK, IDOK);
end;
