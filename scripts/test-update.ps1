# Real updates: from 0.1.9, which was called "razzia", to the current version with its installer; then to
# the next one from the application, on click then by itself, with a disposable key and a local server.
# Installs and starts Razzia, and commits modified files: disposable machine (CI) only.
param([int]$Port = 8765, [string]$OldCommit = '5648f4e')
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'Installs Razzia and modifies the repository: in CI only.' }
$root = Split-Path $PSScriptRoot
$tmp = New-Item "$env:RUNNER_TEMP/update" -ItemType Directory -Force
$app = "$env:LOCALAPPDATA\razzia"
$data = "$env:LOCALAPPDATA\io.github.ivynotfound.razzia"
$log = "$data\logs\razzia.log"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
# Made-up numbers: the version of the repository may be the same as the old one.
$current = '98.0.0'
$next = '99.0.0'

function Assert([string]$What, [bool]$Condition) {
  if (-not $Condition) { throw "FAILED: $What" }
  Write-Output "ok: $What"
}
function Wait-For([string]$What, [int]$Seconds, [scriptblock]$Condition) {
  for ($i = 0; $i -lt $Seconds * 5 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 200 }
  Assert $What ([bool](& $Condition))
}
function Save-Commit([string]$Message) {
  git -C $root -c user.name=test -c user.email=test@example.test commit -qam $Message
  if ($LASTEXITCODE) { throw 'cannot commit' }
}
function Set-Version([string]$Version) {
  $cargo = Get-Content "$root/Cargo.toml" -Raw
  Set-Content "$root/Cargo.toml" ($cargo -replace '(?m)^version = "[^"]+"', "version = `"$Version`"") -NoNewline
  cargo update --workspace --manifest-path "$root/Cargo.toml"
  if ($LASTEXITCODE) { throw 'Cargo.lock not updated' }
  Save-Commit "test: version $Version"
}
# `Select-String` stops the script on a missing file, whatever its `-ErrorAction`: the log may not exist yet.
function Get-Starts([string]$Version) {
  if (-not (Test-Path $log)) { return 0 }
  @(Select-String $log -Pattern "started version=`"$([regex]::Escape($Version))`"" -Encoding utf8 -ErrorAction SilentlyContinue).Count
}

# A single installation, under the displayed name, capital letter included.
function Test-Installation([string]$Version) {
  $entries = @(Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' | Get-ItemProperty | Where-Object DisplayName -Match 'razzia')
  Assert "a single entry in the installed programs: $($entries.DisplayName -join ', ') $($entries.DisplayVersion -join ', ')" ($entries.Count -eq 1 -and $entries[0].DisplayName -ceq 'Razzia' -and $entries[0].DisplayVersion -eq $Version)
  Assert "same folder: $($entries[0].InstallLocation)" ($entries[0].InstallLocation.Trim('"') -eq $app)
  # The installer leaves one in each place.
  foreach ($place in 'Programs', 'Desktop') {
    $links = @(Get-ChildItem ([Environment]::GetFolderPath($place)) -Recurse -Filter '*razzia*')
    Assert "a single shortcut in ${place}: $($links.Name -join ', ')" ($links.Count -eq 1 -and $links[0].Name -ceq 'Razzia.lnk')
    Assert 'it points to the program' ((New-Object -ComObject WScript.Shell).CreateShortcut($links[0].FullName).TargetPath -eq "$app\razzia.exe")
  }
  $runKey = Get-Item $run
  $names = @($runKey.Property | Where-Object { $_ -match 'razzia' })
  Assert "a single start with Windows: $($names -join ', ')" ($names.Count -eq 1 -and $runKey.GetValue($names[0]) -eq "`"$app\razzia.exe`" --hidden")
  $file = (Get-Item "$app/razzia.exe").VersionInfo
  Assert "file properties: $($file.ProductName), $($file.FileDescription), $($file.ProductVersion)" ($file.ProductName -ceq 'Razzia' -and $file.FileDescription -ceq 'Razzia' -and $file.ProductVersion -eq $Version)
}

# By its name, as a screen reader does. The CI machine is in English.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
# A single click, on a button that has been shown and enabled for two seconds. `$Effect` tells whether it
# counted: a lost click is a failure, never repeated. `-Mouse` clicks as the user does; otherwise, as a
# screen reader does, which works even if the button is outside the CI screen.
Add-Type -Namespace Rz -Name Mouse -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, IntPtr extra);'
function Invoke-Button([string]$Name, [scriptblock]$Effect, [switch]$Mouse) {
  $A = [Windows.Automation.AutomationElement]
  $both = { param($x, $y) [Windows.Automation.AndCondition]::new($x, $y) }
  $is = { param($property, $value) [Windows.Automation.PropertyCondition]::new($property, $value) }
  $window = & $both (& $is $A::NameProperty 'Razzia') (& $is $A::ProcessIdProperty (Get-Process razzia).Id)
  $button = & $both (& $is $A::NameProperty $Name) (& $is $A::ControlTypeProperty ([Windows.Automation.ControlType]::Button))
  $found = $null; $stable = 0
  for ($i = 0; $i -lt 60 -and $stable -lt 4; $i++) {
    Start-Sleep -Milliseconds 500
    $found = $A::RootElement.FindFirst('Children', $window)?.FindFirst('Descendants', $button)
    # `aria-disabled` is read here.
    $stable = if ($found -and $found.Current.IsEnabled) { $stable + 1 } else { 0 }
  }
  if ($stable -ge 4) {
    if ($Mouse) {
      $null = [Rz.Mouse]::SetForegroundWindow([IntPtr]$A::RootElement.FindFirst('Children', $window).Current.NativeWindowHandle)
      Start-Sleep -Milliseconds 500
      $r = $found.Current.BoundingRectangle
      $null = [Rz.Mouse]::SetCursorPos($r.X + $r.Width / 2, $r.Y + $r.Height / 2)
      Start-Sleep -Milliseconds 200
      [Rz.Mouse]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [Rz.Mouse]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    }
    else { $found.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    for ($i = 0; $i -lt 50; $i++) { if (& $Effect) { return Write-Output "ok: click on `"$Name`"" }; Start-Sleep -Milliseconds 200 }
  }
  $state = if (-not $found) { 'not found' } elseif ($stable -lt 4) { 'disabled' } else { 'clicked, without effect' }
  $seen = $A::RootElement.FindFirst('Children', $window)?.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique
  throw "FAILED: button `"$Name`" $state. On screen: $($seen -join ' | ')"
}

Push-Location $PSScriptRoot
npm ci --no-audit --no-fund
Pop-Location
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [guid]::NewGuid().ToString()
node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" signer generate --ci -p $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -w "$tmp/test.key" | Out-Null
if ($LASTEXITCODE) { throw 'disposable key not created' }

# --- An old version that users installed, built by its own script, which had a French name.
$head = git -C $root rev-parse HEAD
git -C $root checkout -q --detach $OldCommit
if ($LASTEXITCODE) { throw "commit $OldCommit not found" }
& "$PSScriptRoot/installateur.ps1"
Copy-Item "$root/target/release/bundle/nsis/*-setup.exe" "$tmp/old.exe"
git -C $root checkout -q --detach $head
if ($LASTEXITCODE) { throw 'cannot return to the current version' }

# --- Current version: the shipped one, except the key and the address.
$conf = "$root/src-tauri/tauri.conf.json"
$json = Get-Content $conf -Raw | ConvertFrom-Json -AsHashtable
$json.plugins.updater.pubkey = Get-Content "$tmp/test.key.pub" -Raw
$json.plugins.updater.endpoints = @("http://127.0.0.1:$Port/latest.json")
$json.plugins.updater.dangerousInsecureTransportProtocol = $true
$json | ConvertTo-Json -Depth 20 | Set-Content $conf -Encoding utf8NoBOM
Set-Version $current
& "$PSScriptRoot/build-installer.ps1"
Copy-Item "$root/target/release/bundle/nsis/*-setup.exe" "$tmp/current.exe"

# --- Next version, by the real publication script, stopped before GitHub.
Set-Version $next
& "$PSScriptRoot/publish.ps1" -Key "$tmp/test.key" -NoDraft
$publication = "$root/target/publication"
$manifest = Get-Content "$publication/latest.json" -Raw | ConvertFrom-Json
$platform = $manifest.platforms.'windows-x86_64'
Assert "latest.json announces $next and points to the GitHub release" ($manifest.version -eq $next -and $platform.url -ceq "https://github.com/IvyNotFound/razzia/releases/download/v$next/Razzia_${next}_x64-setup.exe")
$digest = (Get-FileHash "$publication/Razzia_${next}_x64-setup.exe").Hash.ToLowerInvariant()
Assert 'the disposable password has left the environment' (-not (Test-Path Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD))
Assert 'licenses attached' ((Get-Item "$publication/LICENSES.txt").Length -gt 50000)
Assert 'SHA256SUMS matches the file' ((Get-Content "$publication/SHA256SUMS" -Raw).StartsWith($digest))

# --- Local server: same latest.json, except the address of the file. The address is not signed, the file is.
$platform.url = "http://127.0.0.1:$Port/Razzia_${next}_x64-setup.exe"
$manifest | ConvertTo-Json -Depth 5 | Set-Content "$publication/latest.json" -Encoding utf8NoBOM
$code = @'
const { createServer } = require("node:http"), { readFile } = require("node:fs"), { basename, join } = require("node:path");
const [folder, port] = process.argv.slice(2);
createServer((ask, answer) => readFile(join(folder, basename(ask.url)), (error, file) => {
  console.log(ask.url);
  answer.writeHead(error ? 404 : 200, { "content-length": file?.length ?? 0 });
  // The installer comes slowly: time to close the window during the download.
  setTimeout(() => answer.end(file), ask.url.endsWith(".exe") ? 15000 : 0);
})).listen(+port, "127.0.0.1");
'@
Set-Content "$tmp/server.cjs" $code
$server = Start-Process node "`"$tmp/server.cjs`" `"$publication`" $Port" -PassThru -WindowStyle Hidden -RedirectStandardOutput "$tmp/requests.txt"

try {
  # --- An existing user: settings, session and start with Windows.
  if ((Test-Path $app) -or (Test-Path $data)) { throw 'Razzia is already installed here: test refused.' }
  Start-Process "$tmp/old.exe" '/S' -Wait
  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For 'first start' 30 { Test-Path "$data/razzia.db" }
  Start-Sleep -Seconds 2
  Get-Process razzia | Stop-Process
  Start-Sleep -Seconds 1
  node --no-warnings "$PSScriptRoot/disable-stores.cjs" "$data/razzia.db"
  if ($LASTEXITCODE) { throw 'settings not written' }
  $null = New-Item "$data/sessions/epic" -ItemType Directory -Force
  Set-Content "$data/sessions/epic/marker" 'session'
  $open = 'const { DatabaseSync } = require("node:sqlite"); const db = new DatabaseSync(process.argv[1]); '
  $read = $open + 'console.log(JSON.stringify(db.prepare("SELECT value FROM setting WHERE key = ?").get(process.argv[2])));'
  # The engine keeps its database locked while it runs: a copy is read, write-ahead log included.
  function Read-Settings([string]$Key = 'settings') {
    Remove-Item "$tmp/copy.db*"
    Get-ChildItem "$data/razzia.db", "$data/razzia.db-wal" -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_ "$tmp/$($_.Name -replace '^razzia', 'copy')" }
    node --no-warnings -e $read "$tmp/copy.db" $Key
  }
  $settings = Read-Settings
  Assert "settings read: $settings" ($settings -match 'onboarding_done')

  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For 'start with Windows registered' 30 { $null -ne (Get-ItemProperty $run).razzia }

  # --- Installed over the old one, without closing it.
  Start-Process "$tmp/current.exe" '/S' -Wait
  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For "version $current started" 30 { (Get-Starts $current) -ge 1 }
  Start-Sleep -Seconds 3
  Test-Installation $current
  Assert 'settings kept' ((Read-Settings) -eq $settings)
  # Up to 1.0.1, the log folder and its lines were in French.
  Assert 'old log folder taken over' (-not (Test-Path "$data\journaux") -and (Select-String $log -Pattern 'démarrage version=' -Encoding utf8 -Quiet))

  # --- The search at startup finds the version, and downloads nothing.
  Wait-For "version $next found at startup" 60 { Select-String $log -Pattern "update search version=.*$([regex]::Escape($next))" -Encoding utf8 -Quiet }
  Start-Sleep -Seconds 5
  $requests = @(Get-Content "$tmp/requests.txt")
  Assert "setting off, nothing is downloaded without a click ($($requests -join ', '))" ($requests.Count -eq 1 -and $requests[0] -eq '/latest.json')

  # --- The user opens the window, clicks the real button, then closes the window.
  Start-Process "$app/razzia.exe" -Wait
  Invoke-Button 'Update' -Mouse { @(Get-Content "$tmp/requests.txt") -match '\.exe$' }
  Invoke-Button 'Close' { -not $A::RootElement.FindFirst('Children', $window) }
  $openings = @(Select-String $log -Pattern 'window ready' -Encoding utf8).Count

  Wait-For "version $next started by itself" 90 { (Get-Starts $next) -ge 1 }
  Start-Sleep -Seconds 5
  Assert 'a single instance' (@(Get-Process razzia).Count -eq 1)
  Assert 'stop announced by the updater' ([bool](Select-String $log -Pattern 'stopping for an update' -Encoding utf8 -Quiet))
  Assert 'came back hidden' (@(Select-String $log -Pattern 'window ready' -Encoding utf8).Count -eq $openings)
  Test-Installation $next
  Assert 'settings kept' ((Read-Settings) -eq $settings)
  Assert 'session kept' ((Get-Content "$data/sessions/epic/marker") -eq 'session')
  Write-Output 'Update on click successful, nothing lost.'

  # --- The same version again, with the database changed while Razzia is stopped. `$Edit` is JavaScript.
  function Restart-Current([string]$Edit, [hashtable]$Start = @{}) {
    Get-Process razzia | Stop-Process
    Start-Sleep -Seconds 1
    Start-Process "$tmp/current.exe" '/S' -Wait
    node --no-warnings -e ($open + $Edit) "$data/razzia.db"
    if ($LASTEXITCODE) { throw 'database not changed' }
    Start-Process "$app/razzia.exe" @Start
  }
  function Get-Lines([string]$Pattern) { @(Select-String $log -Pattern $Pattern -Encoding utf8).Count }
  function Get-Downloads { @(@(Get-Content "$tmp/requests.txt") -match '\.exe$').Count }
  $hidden = @{ ArgumentList = '--hidden' }
  $tried = 'db.prepare("INSERT OR REPLACE INTO setting (key, value) VALUES (?, ?)").run("update_tried", '

  # --- By itself, hidden. The setting is missing, as for everyone who comes from 1.0.2: it is on.
  $starts = Get-Starts $next
  $clicks = Get-Lines 'update requested'
  Restart-Current 'const s = JSON.parse(db.prepare("SELECT value FROM setting WHERE key = ?").get("settings").value); delete s.install_updates; db.prepare("UPDATE setting SET value = ? WHERE key = ?").run(JSON.stringify(s), "settings");' $hidden
  $settings = Read-Settings
  Assert 'the setting is missing' ($settings -match 'onboarding_done' -and $settings -notmatch 'install_updates')
  $shown = [Collections.Generic.HashSet[string]]::new()
  Wait-For "version $next installed by itself" 120 {
    # Installer included: its file is named after the application. Razzia itself always owns a technical
    # window without a title, which nobody sees.
    Get-Process *razzia* | Where-Object { $_.MainWindowHandle -ne 0 -and ($_.Name -ne 'razzia' -or $_.MainWindowTitle) } | ForEach-Object { $null = $shown.Add($_.Name) }
    (Get-Starts $next) -gt $starts
  }
  Start-Sleep -Seconds 5
  Assert "no window at any time: $($shown -join ', ')" ($shown.Count -eq 0)
  Assert 'nobody clicked' ((Get-Lines 'update requested') -eq $clicks -and (Get-Lines 'installing the update found at startup') -eq 1)
  Assert 'a single instance' (@(Get-Process razzia).Count -eq 1)
  Assert 'came back hidden' ((Get-Lines 'window ready') -eq $openings)
  Test-Installation $next
  Assert 'settings kept' ((Read-Settings) -eq $settings)
  Assert 'session kept' ((Get-Content "$data/sessions/epic/marker") -eq 'session')
  # Erased when the notification is sent.
  Assert 'the finished update was told' ((Read-Settings 'update_tried') -eq '{"value":""}')

  # --- By itself, with the window open: it comes back.
  $starts = Get-Starts $next
  Restart-Current ''
  Wait-For "version $next installed by itself, window open" 120 { (Get-Starts $next) -gt $starts }
  Wait-For 'the window came back' 30 { (Get-Lines 'window ready') -eq $openings + 2 }

  # --- An installation that changed nothing: never tried again.
  $starts = Get-Starts $next
  $downloads = Get-Downloads
  Restart-Current "$tried `"$next`");" $hidden
  Wait-For 'a failed version is not tried again' 60 { Get-Lines 'already tried once' }
  Start-Sleep -Seconds 5
  Assert 'nothing downloaded, nothing installed' ((Get-Downloads) -eq $downloads -and (Get-Starts $next) -eq $starts)
  Write-Output 'Automatic update successful, without a loop.'

  # The check that follows a publication, on the same server.
  & "$PSScriptRoot/verify-release.ps1" $next -Address "http://127.0.0.1:$Port"
}
finally {
  Get-Process razzia -ErrorAction SilentlyContinue | Stop-Process
  Stop-Process -Id $server.Id -ErrorAction SilentlyContinue
  if (Test-Path $log) { Get-Content $log -Encoding utf8 | Select-Object -Last 25 }
}
