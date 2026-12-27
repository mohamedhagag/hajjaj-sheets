; The Windows installer. Built with Inno Setup 6:
;   iscc /DVersion=0.2.0 /DExe=C:\path\hajjaj-sheets.exe /O<folder> packaging\setup.iss
;
; It installs for the current user only, which needs no administrator, so the app can later
; replace itself when it updates.
#ifndef Version
  #error Pass /DVersion
#endif
#ifndef Exe
  #error Pass /DExe
#endif

[Setup]
; Never change the id: it is how Windows recognises an existing install. src/setup.rs has it too.
AppId=HajjajSheets
AppName=Hajjaj Sheets
AppVersion={#Version}
AppPublisher=mohamedhagag
AppPublisherURL=https://github.com/mohamedhagag/hajjaj-sheets
VersionInfoVersion={#Version}
DefaultDirName={autopf}\Hajjaj Sheets
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\hajjaj-sheets.exe
UninstallDisplayName=Hajjaj Sheets
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputBaseFilename=Hajjaj-Sheets-Setup-windows-x86_64
; A running copy may hold unsaved work, so ask for it to be closed instead of closing it.
AppMutex=HajjajSheetsRunning
CloseApplications=no
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
; An installer older than the installed copy leaves it alone, since that copy updated itself.
Source: "{#Exe}"; DestDir: "{app}"; DestName: "hajjaj-sheets.exe"; Flags: replacesameversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Hajjaj Sheets"; Filename: "{app}\hajjaj-sheets.exe"
Name: "{autodesktop}\Hajjaj Sheets"; Filename: "{app}\hajjaj-sheets.exe"; Tasks: desktopicon

; Offers the app under "Open with". What opens these files by default does not change.
[Registry]
Root: HKA; Subkey: "Software\Classes\HajjajSheets.Workbook"; ValueType: string; ValueData: "{cm:Workbook}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\HajjajSheets.Workbook\DefaultIcon"; ValueType: string; ValueData: "{app}\hajjaj-sheets.exe,0"
Root: HKA; Subkey: "Software\Classes\HajjajSheets.Workbook\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Hajjaj Sheets"
Root: HKA; Subkey: "Software\Classes\HajjajSheets.Workbook\shell\open\command"; ValueType: string; ValueData: """{app}\hajjaj-sheets.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.xlsx\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xlsm\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xls\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.xlsb\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.ods\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.csv\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.tsv\OpenWithProgids"; ValueType: string; ValueName: "HajjajSheets.Workbook"; ValueData: ""; Flags: uninsdeletevalue

; Lets the user choose the app as the default in the Settings app.
Root: HKA; Subkey: "Software\Hajjaj Sheets"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Hajjaj Sheets"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Hajjaj Sheets"
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "Hajjaj Sheets"; ValueData: "Software\Hajjaj Sheets\Capabilities"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsx"; ValueData: "HajjajSheets.Workbook"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsm"; ValueData: "HajjajSheets.Workbook"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xls"; ValueData: "HajjajSheets.Workbook"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".xlsb"; ValueData: "HajjajSheets.Workbook"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ods"; ValueData: "HajjajSheets.Workbook"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".csv"; ValueData: "HajjajSheets.Workbook"
Root: HKA; Subkey: "Software\Hajjaj Sheets\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tsv"; ValueData: "HajjajSheets.Workbook"

[CustomMessages]
en.Workbook=Spreadsheet
ar.Workbook=جدول بيانات

[Run]
Filename: "{app}\hajjaj-sheets.exe"; Description: "{cm:LaunchProgram,Hajjaj Sheets}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; What an interrupted update may leave behind.
Type: files; Name: "{app}\.hajjaj-sheets*"
