# Installs, starts, then uninstalls for real, and checks that nothing is left.
# For a disposable machine (CI). Elsewhere, the person must agree: -Consent.
param(
  [Parameter(Mandatory)][string]$Installer,
  # Database and sessions created by the real engine: `budgets.ps1 -Keep <folder>`.
  [Parameter(Mandatory)][string]$DataFolder,
  [switch]$Consent
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -and -not $Consent) { throw 'This script installs Razzia on this machine. Run again with -Consent.' }

$id = 'io.github.ivynotfound.razzia'
$app = "$env:LOCALAPPDATA\razzia"
$data = "$env:LOCALAPPDATA\$id"
$log = "$data\logs\razzia.log"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
if ((Test-Path $app) -or (Test-Path $data)) { throw 'Razzia is already installed here: test refused.' }

function Assert([string]$What, [bool]$Condition) {
  if (-not $Condition) { throw "FAILED: $What" }
  Write-Output "ok: $What"
}
function Wait-For([string]$What, [scriptblock]$Condition) {
  for ($i = 0; $i -lt 150 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 200 }
  Assert $What (& $Condition)
}
function Get-Run { (Get-ItemProperty $run -ErrorAction SilentlyContinue).razzia }
function Get-Shortcuts {
  Get-ChildItem ([Environment]::GetFolderPath('Programs')), ([Environment]::GetFolderPath('Desktop')) -Recurse -Filter '*razzia*' -ErrorAction SilentlyContinue
}
function Install-Razzia {
  $p = Start-Process $Installer '/S' -PassThru -Wait
  Assert 'silent installation' ($p.ExitCode -eq 0)
}
function Start-Razzia {
  Start-Process "$app\razzia.exe" '--hidden'
  Wait-For 'log written' { Test-Path $log }
  Wait-For 'start with Windows registered' { $null -ne (Get-Run) }
  Assert 'the startup command points to the installed program' ((Get-Run) -eq "`"$app\razzia.exe`" --hidden")
  # Second run: creates the interface cache, which the uninstall must remove.
  Start-Process "$app\razzia.exe"
  Wait-For 'engine running' { Select-String $log -Pattern 'state phase=' -Encoding utf8 -Quiet }
  # On the program really shipped, not only on the one that comes out of the compiler.
  & "$PSScriptRoot/guard-trial.ps1" -Log $log
  Wait-For 'window opened' { Select-String $log -Pattern 'window ready' -Encoding utf8 -Quiet }
}
# Another process keeps a session file open, like a store window that is closing.
function Lock-Session([int]$Seconds) {
  $file = (Get-ChildItem "$data\sessions" -Recurse -File -Filter Cookies -ErrorAction SilentlyContinue | Select-Object -First 1).FullName
  if (-not $file) {
    $file = "$data\sessions\epic\Cookies"
    $null = New-Item (Split-Path $file) -ItemType Directory -Force
    Set-Content $file 'test'
  }
  $code = "`$f = [IO.File]::Open('$file', 'Open', 'ReadWrite', 'None'); New-Item '$env:TEMP\razzia-lock' -Force; Start-Sleep $Seconds; `$f.Close()"
  Remove-Item "$env:TEMP\razzia-lock" -ErrorAction SilentlyContinue
  $p = Start-Process pwsh -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru -WindowStyle Hidden
  Wait-For "session file locked for $Seconds s" { Test-Path "$env:TEMP\razzia-lock" } | Out-Host
  $p
}
function Uninstall-Razzia([string]$Options, [int]$Code = 0) {
  # _?=: the uninstaller does not copy itself elsewhere, so -Wait really waits for the end.
  $p = Start-Process "$app\uninstall.exe" "/S $Options _?=$app" -PassThru -Wait
  Assert "silent uninstall, code $Code" ($p.ExitCode -eq $Code)
  Remove-Item "$app\uninstall.exe" -ErrorAction SilentlyContinue # consequence of _?=
  if ((Test-Path $app) -and -not (Get-ChildItem $app -Force)) { Remove-Item $app }
  Assert 'program removed' (-not (Test-Path $app))
  Assert 'process stopped' (-not (Get-Process razzia -ErrorAction SilentlyContinue))
  Assert 'start with Windows removed' ($null -eq (Get-Run))
  Assert 'Task Manager setting removed' ($null -eq (Get-ItemProperty $approved -ErrorAction SilentlyContinue).razzia)
  Assert 'shortcuts removed' (-not (Get-Shortcuts))
  $left = @(reg.exe query 'HKCU\Software' /s /f razzia 2>$null | Select-String '^HKEY')
  reg.exe query 'HKCU\Software' /s /f razzia 2>$null | Where-Object { $_ -match 'razzia|^HKEY' } | ForEach-Object { Write-Output "  registry: $_" }
  # Traces that Explorer keeps for any program, out of reach of an uninstaller.
  $left = $left | Where-Object { $_ -notmatch 'MuiCache|AppCompatFlags|FeatureUsage|UserAssist|\\Shell\\BagMRU' }
  Assert 'no registry key left' (-not $left)
}

# The CI machine is an administrator: so the requested level is read from the manifest.
$bytes = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($Installer))
Assert 'the installer does not ask for administrator rights' ($bytes -match 'requestedExecutionLevel level="(asInvoker)"')

Install-Razzia
Assert 'Start menu shortcut' ([bool](Get-Shortcuts))
Assert 'listed in the installed programs' (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\razzia')
# Without this value, the uninstaller would ask for its language. `cargo test` checks the 32 languages.
$language = (Get-ItemProperty 'HKCU:\Software\IvyNotFound\razzia').'Installer Language'
Assert "the installer speaks the language of Windows ($((Get-UICulture).Name), $language)" ($language -eq '1033' -and (Get-UICulture).TwoLetterISOLanguageName -eq 'en')
Assert 'nothing at startup before the first run' ($null -eq (Get-Run))

# Data from the real engine, tutorial done, stores off: each start would otherwise trigger a check, and CI
# has no reason to call the stores more than once.
$null = New-Item $data -ItemType Directory -Force
Copy-Item "$DataFolder\*" $data -Recurse
node --no-warnings "$PSScriptRoot/disable-stores.cjs" "$data\razzia.db"
if ($LASTEXITCODE) { throw 'settings not written' }
$sessions = @(Get-ChildItem "$data\sessions" -Recurse -File -ErrorAction SilentlyContinue)
Write-Output "sessions created by the engine: $($sessions.Count) files, $(@($sessions | Where-Object Name -EQ 'Cookies').Count) cookie files"
if (-not $sessions) { # no offer of the day needed a store page
  $null = New-Item "$data\sessions\epic" -ItemType Directory -Force
  Set-Content "$data\sessions\epic\test" 'test'
}
# Log folder of the versions up to 1.0.1: it must go too.
$null = New-Item "$data\journaux" -ItemType Directory
Set-Content "$data\journaux\razzia.log" 'old log'
Start-Razzia
Assert 'old log folder taken over' (-not (Test-Path "$data\journaux") -and (Select-String $log -Pattern 'old log' -Quiet))
# Disabled in Task Manager: the value must go too.
if (-not (Test-Path $approved)) { $null = New-Item $approved -Force }
Set-ItemProperty $approved razzia ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary
# Never started since the update: the uninstaller alone removes it.
$null = New-Item "$data\journaux" -ItemType Directory
Set-Content "$data\journaux\razzia.log" 'old log'
Write-Output '--- uninstall that keeps the data'
Uninstall-Razzia ''
$kept = Get-ChildItem $data -Name | Sort-Object
Assert "only the database and the sessions are left ($($kept -join ', '))" (($kept -contains 'razzia.db') -and -not ($kept -notmatch '^(razzia\.db(-wal|-shm)?|sessions)$'))
Assert 'sessions intact' ((Get-ChildItem "$data\sessions" -Recurse -File).Count -gt 0)

Write-Output '--- deletion, with a session file locked for five seconds'
Install-Razzia
Start-Razzia
$null = Lock-Session 5
Uninstall-Razzia '/DELETEAPPDATA'
Assert 'data deleted, sessions included' (-not (Test-Path $data))

Write-Output '--- impossible deletion: it must be reported'
Install-Razzia
$lock = Lock-Session 60
Uninstall-Razzia '/DELETEAPPDATA' 3
Assert 'the locked file is still there' (Test-Path "$data\sessions\epic\Cookies")
Stop-Process -Id $lock.Id
$lock.WaitForExit()
Remove-Item $data -Recurse -Force
Write-Output 'Everything is clean.'
