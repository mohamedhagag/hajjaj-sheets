# Installs, opens and uninstalls the app the way a person would. With -UpdatesTo it also waits
# for the installed copy to update itself to that published release.
# It changes the current user's install and settings: meant for a throwaway machine.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Version, [string]$UpdatesTo, [string]$Shots = 'shots')
$ErrorActionPreference = 'Stop'

$dir = "$env:LOCALAPPDATA\Programs\Hajjaj Sheets"
$exe = "$dir\hajjaj-sheets.exe"
$settings = "$env:APPDATA\hajjaj-sheets\settings.json"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\HajjajSheets_is1'
$openWith = 'HKCU:\Software\Classes\.xlsx\OpenWithProgids'
$links = "$([Environment]::GetFolderPath('Programs'))\Hajjaj Sheets.lnk", "$([Environment]::GetFolderPath('Desktop'))\Hajjaj Sheets.lnk"
New-Item -ItemType Directory -Force $Shots | Out-Null

function Check($what, $ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}
function Silent($program, $more) {
    (Start-Process $program (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $more) -Wait -PassThru).ExitCode
}
function Settings($json) {
    New-Item -ItemType Directory -Force (Split-Path $settings) | Out-Null
    Set-Content $settings $json
}
function Open($shot) {
    Set-Content "$env:TEMP\opened.csv" "Item,Qty`nPens,12"
    $p = Start-Process $exe "`"$env:TEMP\opened.csv`"" -PassThru
    foreach ($i in 1..60) {
        Start-Sleep 1
        $p.Refresh()
        if ($p.HasExited) { throw "FAILED: the app stopped with code $($p.ExitCode)" }
        if ($p.MainWindowTitle -like '*opened*Hajjaj Sheets*') { break }
    }
    Check "the window opens with the file ($($p.MainWindowTitle))" ($p.MainWindowTitle -like '*opened*Hajjaj Sheets*')
    Start-Sleep 3
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
    [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $bmp.Save("$((Resolve-Path $Shots).Path)\$shot.png")
    $p
}
function Close($p) {
    $p.CloseMainWindow() | Out-Null
    Check 'the window closes' $p.WaitForExit(20000)
}

Check 'the installer succeeds' ((Silent $Setup '/TASKS=desktopicon') -eq 0)
Check 'the program is installed for this user' (Test-Path $exe)
Check 'shortcuts are made' (($links | Where-Object { Test-Path $_ }).Count -eq 2)
Check "Windows lists version $Version" ((Get-ItemProperty $key).DisplayVersion -eq $Version)
Check 'the app is offered under Open with' ((Get-Item $openWith).Property -contains 'HajjajSheets.Workbook')

if ($UpdatesTo) {
    $release = Invoke-RestMethod "https://api.github.com/repos/mohamedhagag/hajjaj-sheets/releases/tags/v$UpdatesTo" -Headers @{ Authorization = "Bearer $env:GH_TOKEN" }
    $want = ($release.assets | Where-Object name -eq 'Hajjaj-Sheets-windows-x86_64.exe').digest -replace '^sha256:'
    # GitHub limits anonymous requests per address, and these machines share theirs: try again.
    foreach ($try in 1..6) {
        Settings '{}'
        $p = Open 'before-update'
        foreach ($i in 1..60) {
            Start-Sleep 1
            $done = (Test-Path $exe) -and (Get-FileHash $exe).Hash -eq $want
            if ($done) { break }
        }
        Close $p
        if ($done) { break }
        Write-Host "not updated on try $try"
        Start-Sleep 60
    }
    Check "the installed copy became the published $UpdatesTo" $done
}

Settings '{"no_auto_update": true}'
$p = Open 'installed'
if ($UpdatesTo) { Check "Windows lists version $UpdatesTo" ((Get-ItemProperty $key).DisplayVersion -eq $UpdatesTo) }
Check 'installing over a running copy is refused' ((Silent $Setup) -ne 0)
Check 'the running copy is left open' (-not $p.HasExited)
Close $p

if ($UpdatesTo) {
    $before = (Get-FileHash $exe).Hash
    Check 'the older installer runs again' ((Silent $Setup) -eq 0)
    Check 'it does not undo the update' ((Get-FileHash $exe).Hash -eq $before)
}

Silent "$dir\unins000.exe" | Out-Null
foreach ($i in 1..20) { if (Test-Path $dir) { Start-Sleep 1 } }
Get-ChildItem -Force $dir -ErrorAction SilentlyContinue | Out-Host
Check 'uninstalling removes everything' (-not (Test-Path $dir) -and -not (Test-Path $key) -and -not ($links | Where-Object { Test-Path $_ }))
Check 'the user''s settings stay' (Test-Path $settings)
