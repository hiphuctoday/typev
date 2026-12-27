# Installs, updates and removes typev silently. Meant for a clean CI machine:
# it replaces any installed typev and closes a running one.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This changes the installed typev, so it only runs in CI.' }

$setup = Resolve-Path "$PSScriptRoot\..\target\installer\typev-setup.exe"
$dir = "$env:LOCALAPPDATA\Programs\typev"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

function Assert($ok, $what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}
function Invoke-Setup($file, $extra) {
    $p = Start-Process $file -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $extra) -PassThru
    if (-not $p.WaitForExit(90000)) { throw "$file did not finish" }
    Assert ($p.ExitCode -eq 0) "$(Split-Path $file -Leaf) exits with 0"
}
# The tray program, not a settings window.
function Get-Typev {
    Get-CimInstance Win32_Process -Filter "Name='typev.exe'" |
        Where-Object { $_.ExecutablePath -eq "$dir\typev.exe" -and $_.CommandLine -notmatch '--settings' }
}

Invoke-Setup $setup '/TASKS=startup'
Start-Sleep 3
Assert (Test-Path "$dir\typev.exe") 'program is installed for this user'
Assert ((Get-ItemProperty $run).typev -eq "`"$dir\typev.exe`"") 'starts with Windows'
$first = @(Get-Typev)
Assert ($first.Count -eq 1) 'typev is running after a silent install'

# Same steps as an automatic update: typev is running and in use.
Invoke-Setup $setup
Start-Sleep 3
$second = @(Get-Typev)
Assert ($second.Count -eq 1) 'typev is running after an update'
Assert ($second[0].ProcessId -ne $first[0].ProcessId) 'the update restarted typev'
Assert ((Get-ItemProperty $run).typev) 'the startup choice is kept'

Invoke-Setup "$dir\unins000.exe"
Start-Sleep 3
Assert (-not (Test-Path "$dir\typev.exe")) 'program is removed'
Assert (@(Get-Typev).Count -eq 0) 'typev is closed'
Assert (-not (Get-ItemProperty $run).typev) 'no longer starts with Windows'
