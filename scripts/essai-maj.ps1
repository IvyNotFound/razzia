# Vraies mises à jour : de la 0.1.9, qui s'appelait « razzia », à la version actuelle avec son
# installateur ; puis à la suivante depuis l'application, avec une clé jetable et un serveur local.
# Installe et lance razzia, et valide des fichiers modifiés : machine jetable (CI) seulement.
param([int]$Port = 8765, [string]$Ancienne = '5648f4e')
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'Installe razzia et modifie le dépôt : en CI seulement.' }
$root = Split-Path $PSScriptRoot
$tmp = New-Item "$env:RUNNER_TEMP/maj" -ItemType Directory -Force
$app = "$env:LOCALAPPDATA\razzia"
$data = "$env:LOCALAPPDATA\io.github.ivynotfound.razzia"
$log = "$data\journaux\razzia.log"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
# Numéros fictifs : la version du dépôt peut être la même que l'ancienne.
$actuelle = '98.0.0'
$suivante = '99.0.0'

function Assert([string]$Quoi, [bool]$Vrai) {
  if (-not $Vrai) { throw "ÉCHEC : $Quoi" }
  Write-Output "ok : $Quoi"
}
function Wait-For([string]$Quoi, [int]$Secondes, [scriptblock]$Condition) {
  for ($i = 0; $i -lt $Secondes * 5 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 200 }
  Assert $Quoi ([bool](& $Condition))
}
function Save-Commit([string]$Message) {
  git -C $root -c user.name=essai -c user.email=essai@example.test commit -qam $Message
  if ($LASTEXITCODE) { throw 'commit impossible' }
}
function Set-Version([string]$Version) {
  $cargo = Get-Content "$root/Cargo.toml" -Raw
  Set-Content "$root/Cargo.toml" ($cargo -replace '(?m)^version = "[^"]+"', "version = `"$Version`"") -NoNewline
  cargo update --workspace --manifest-path "$root/Cargo.toml"
  if ($LASTEXITCODE) { throw 'Cargo.lock non mis à jour' }
  Save-Commit "essai : version $Version"
}
function Get-Demarrages([string]$Version) {
  @(Select-String $log -Pattern "démarrage version=`"$([regex]::Escape($Version))`"" -Encoding utf8 -ErrorAction SilentlyContinue).Count
}

# Une seule installation, sous le nom affiché, majuscule comprise.
function Test-Installation([string]$Version) {
  $entrees = @(Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' | Get-ItemProperty | Where-Object DisplayName -Match 'razzia')
  Assert "une seule entrée dans les programmes : $($entrees.DisplayName -join ', ') $($entrees.DisplayVersion -join ', ')" ($entrees.Count -eq 1 -and $entrees[0].DisplayName -ceq 'Razzia' -and $entrees[0].DisplayVersion -eq $Version)
  Assert "même dossier : $($entrees[0].InstallLocation)" ($entrees[0].InstallLocation.Trim('"') -eq $app)
  # L'installateur en pose un par endroit.
  foreach ($endroit in 'Programs', 'Desktop') {
    $liens = @(Get-ChildItem ([Environment]::GetFolderPath($endroit)) -Recurse -Filter '*razzia*')
    Assert "un seul raccourci dans $endroit : $($liens.Name -join ', ')" ($liens.Count -eq 1 -and $liens[0].Name -ceq 'Razzia.lnk')
    Assert 'il vise le programme' ((New-Object -ComObject WScript.Shell).CreateShortcut($liens[0].FullName).TargetPath -eq "$app\razzia.exe")
  }
  $cle = Get-Item $run
  $noms = @($cle.Property | Where-Object { $_ -match 'razzia' })
  Assert "un seul démarrage avec Windows : $($noms -join ', ')" ($noms.Count -eq 1 -and $cle.GetValue($noms[0]) -eq "`"$app\razzia.exe`" --hidden")
  $fichier = (Get-Item "$app/razzia.exe").VersionInfo
  Assert "propriétés du fichier : $($fichier.ProductName), $($fichier.FileDescription), $($fichier.ProductVersion)" ($fichier.ProductName -ceq 'Razzia' -and $fichier.FileDescription -ceq 'Razzia' -and $fichier.ProductVersion -eq $Version)
}

# Par son nom, comme un lecteur d'écran. La machine de CI est en anglais.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
# Un seul clic, sur un bouton affiché et actif depuis deux secondes. `$Effet` dit s'il a compté : un clic
# perdu est un échec, jamais répété. `-Souris` clique comme l'utilisateur ; sinon, comme un lecteur
# d'écran, ce qui marche même si le bouton dépasse de l'écran de la CI.
Add-Type -Namespace Rz -Name Souris -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, IntPtr extra);'
function Invoke-Bouton([string]$Nom, [scriptblock]$Effet, [switch]$Souris) {
  $A = [Windows.Automation.AutomationElement]
  $et = { param($x, $y) [Windows.Automation.AndCondition]::new($x, $y) }
  $est = { param($quoi, $valeur) [Windows.Automation.PropertyCondition]::new($quoi, $valeur) }
  $fenetre = & $et (& $est $A::NameProperty 'Razzia') (& $est $A::ProcessIdProperty (Get-Process razzia).Id)
  $bouton = & $et (& $est $A::NameProperty $Nom) (& $est $A::ControlTypeProperty ([Windows.Automation.ControlType]::Button))
  $trouve = $null; $stable = 0
  for ($i = 0; $i -lt 60 -and $stable -lt 4; $i++) {
    Start-Sleep -Milliseconds 500
    $trouve = $A::RootElement.FindFirst('Children', $fenetre)?.FindFirst('Descendants', $bouton)
    # `aria-disabled` se lit ici.
    $stable = if ($trouve -and $trouve.Current.IsEnabled) { $stable + 1 } else { 0 }
  }
  if ($stable -ge 4) {
    if ($Souris) {
      $null = [Rz.Souris]::SetForegroundWindow([IntPtr]$A::RootElement.FindFirst('Children', $fenetre).Current.NativeWindowHandle)
      Start-Sleep -Milliseconds 500
      $r = $trouve.Current.BoundingRectangle
      $null = [Rz.Souris]::SetCursorPos($r.X + $r.Width / 2, $r.Y + $r.Height / 2)
      Start-Sleep -Milliseconds 200
      [Rz.Souris]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [Rz.Souris]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    }
    else { $trouve.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
    for ($i = 0; $i -lt 50; $i++) { if (& $Effet) { return Write-Output "ok : clic sur « $Nom »" }; Start-Sleep -Milliseconds 200 }
  }
  $etat = if (-not $trouve) { 'introuvable' } elseif ($stable -lt 4) { 'inactif' } else { 'cliqué, sans effet' }
  $vus = $A::RootElement.FindFirst('Children', $fenetre)?.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ } | Select-Object -Unique
  throw "ÉCHEC : bouton « $Nom » $etat. À l'écran : $($vus -join ' | ')"
}

Push-Location $PSScriptRoot
npm ci --no-audit --no-fund
Pop-Location
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [guid]::NewGuid().ToString()
node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" signer generate --ci -p $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -w "$tmp/essai.key" | Out-Null
if ($LASTEXITCODE) { throw 'clé jetable non créée' }

# --- La version que l'auteur a installée, construite par son propre script.
$branche = git -C $root rev-parse HEAD
git -C $root checkout -q --detach $Ancienne
if ($LASTEXITCODE) { throw "commit $Ancienne introuvable" }
& "$PSScriptRoot/installateur.ps1"
Copy-Item "$root/target/release/bundle/nsis/*-setup.exe" "$tmp/ancienne.exe"
git -C $root checkout -q --detach $branche
if ($LASTEXITCODE) { throw 'retour à la version actuelle impossible' }

# --- Version actuelle : la livrée, à la clé et à l'adresse près.
$conf = "$root/src-tauri/tauri.conf.json"
$json = Get-Content $conf -Raw | ConvertFrom-Json -AsHashtable
$json.plugins.updater.pubkey = Get-Content "$tmp/essai.key.pub" -Raw
$json.plugins.updater.endpoints = @("http://127.0.0.1:$Port/latest.json")
$json.plugins.updater.dangerousInsecureTransportProtocol = $true
$json | ConvertTo-Json -Depth 20 | Set-Content $conf -Encoding utf8NoBOM
Set-Version $actuelle
& "$PSScriptRoot/installateur.ps1"
Copy-Item "$root/target/release/bundle/nsis/*-setup.exe" "$tmp/actuelle.exe"

# --- Version suivante, par le vrai script de publication, arrêté avant GitHub.
Set-Version $suivante
& "$PSScriptRoot/publier.ps1" -Cle "$tmp/essai.key" -SansBrouillon
$publication = "$root/target/publication"
$manifeste = Get-Content "$publication/latest.json" -Raw | ConvertFrom-Json
$plateforme = $manifeste.platforms.'windows-x86_64'
Assert "latest.json annonce $suivante et vise la release GitHub" ($manifeste.version -eq $suivante -and $plateforme.url -ceq "https://github.com/IvyNotFound/razzia/releases/download/v$suivante/Razzia_${suivante}_x64-setup.exe")
$empreinte = (Get-FileHash "$publication/Razzia_${suivante}_x64-setup.exe").Hash.ToLowerInvariant()
Assert 'le mot de passe jetable a quitté l''environnement' (-not (Test-Path Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD))
Assert 'licences jointes' ((Get-Item "$publication/LICENCES.txt").Length -gt 50000)
Assert 'SHA256SUMS correspond au fichier' ((Get-Content "$publication/SHA256SUMS" -Raw).StartsWith($empreinte))

# --- Serveur local : le même latest.json, à l'adresse du fichier près. Elle n'est pas signée, le fichier l'est.
$plateforme.url = "http://127.0.0.1:$Port/Razzia_${suivante}_x64-setup.exe"
$manifeste | ConvertTo-Json -Depth 5 | Set-Content "$publication/latest.json" -Encoding utf8NoBOM
$code = @'
const { createServer } = require("node:http"), { readFile } = require("node:fs"), { basename, join } = require("node:path");
const [folder, port] = process.argv.slice(2);
createServer((ask, answer) => readFile(join(folder, basename(ask.url)), (error, file) => {
  console.log(ask.url);
  answer.writeHead(error ? 404 : 200, { "content-length": file?.length ?? 0 });
  // L'installateur arrive lentement : le temps de fermer la fenêtre pendant le téléchargement.
  setTimeout(() => answer.end(file), ask.url.endsWith(".exe") ? 15000 : 0);
})).listen(+port, "127.0.0.1");
'@
Set-Content "$tmp/serveur.cjs" $code
$serveur = Start-Process node "`"$tmp/serveur.cjs`" `"$publication`" $Port" -PassThru -WindowStyle Hidden -RedirectStandardOutput "$tmp/requetes.txt"

try {
  # --- Un utilisateur installé : réglages, session et démarrage avec Windows.
  if ((Test-Path $app) -or (Test-Path $data)) { throw 'razzia est déjà installé ici : essai refusé.' }
  Start-Process "$tmp/ancienne.exe" '/S' -Wait
  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For 'premier démarrage' 30 { Test-Path "$data/razzia.db" }
  Start-Sleep -Seconds 2
  Get-Process razzia | Stop-Process
  Start-Sleep -Seconds 1
  node --no-warnings "$PSScriptRoot/couper-boutiques.cjs" "$data/razzia.db"
  if ($LASTEXITCODE) { throw 'réglages non écrits' }
  $null = New-Item "$data/sessions/epic" -ItemType Directory -Force
  Set-Content "$data/sessions/epic/temoin" 'session'
  $lire = 'const { DatabaseSync } = require("node:sqlite"); const db = new DatabaseSync(process.argv[1]); console.log(JSON.stringify(db.prepare("SELECT value FROM setting WHERE key = ?").get("settings")));'
  # Le moteur garde sa base verrouillée tant qu'il tourne : on en lit une copie, journal compris.
  function Read-Reglages {
    Remove-Item "$tmp/copie.db*"
    Get-ChildItem "$data/razzia.db", "$data/razzia.db-wal" -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_ "$tmp/$($_.Name -replace '^razzia', 'copie')" }
    node --no-warnings -e $lire "$tmp/copie.db"
  }
  $reglages = Read-Reglages
  Assert "réglages lus : $reglages" ($reglages -match 'onboarding_done')

  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For 'démarrage avec Windows inscrit' 30 { $null -ne (Get-ItemProperty $run).razzia }

  # --- Installée par-dessus, sans fermer l'ancienne.
  Start-Process "$tmp/actuelle.exe" '/S' -Wait
  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For "version $actuelle lancée" 30 { (Get-Demarrages $actuelle) -ge 1 }
  Start-Sleep -Seconds 3
  Test-Installation $actuelle
  Assert 'réglages gardés' ((Read-Reglages) -eq $reglages)

  # --- La recherche du démarrage trouve la version, et ne télécharge rien.
  Wait-For "version $suivante trouvée au démarrage" 60 { Select-String $log -Pattern "recherche de mise à jour version=.*$([regex]::Escape($suivante))" -Encoding utf8 -Quiet }
  Start-Sleep -Seconds 5
  $demandes = @(Get-Content "$tmp/requetes.txt")
  Assert "rien n'est téléchargé sans un clic ($($demandes -join ', '))" ($demandes.Count -eq 1 -and $demandes[0] -eq '/latest.json')

  # --- L'utilisateur ouvre la fenêtre, clique sur le vrai bouton, puis ferme la fenêtre.
  Start-Process "$app/razzia.exe" -Wait
  Invoke-Bouton 'Update' -Souris { @(Get-Content "$tmp/requetes.txt") -match '\.exe$' }
  Invoke-Bouton 'Close' { -not $A::RootElement.FindFirst('Children', $fenetre) }
  $ouvertures = @(Select-String $log -Pattern 'fenêtre prête' -Encoding utf8).Count

  Wait-For "version $suivante relancée toute seule" 90 { (Get-Demarrages $suivante) -ge 1 }
  Start-Sleep -Seconds 5
  Assert 'une seule instance' (@(Get-Process razzia).Count -eq 1)
  Assert 'arrêt annoncé par le module' ([bool](Select-String $log -Pattern 'arrêt pour mise à jour' -Encoding utf8 -Quiet))
  Assert 'revenue cachée' (@(Select-String $log -Pattern 'fenêtre prête' -Encoding utf8).Count -eq $ouvertures)
  Test-Installation $suivante
  Assert 'réglages gardés' ((Read-Reglages) -eq $reglages)
  Assert 'session gardée' ((Get-Content "$data/sessions/epic/temoin") -eq 'session')
  Write-Output 'Mise à jour réussie, rien de perdu.'

  # Le contrôle d'après publication, sur le même serveur.
  & "$PSScriptRoot/verifier-release.ps1" $suivante -Adresse "http://127.0.0.1:$Port"
}
finally {
  Get-Process razzia -ErrorAction SilentlyContinue | Stop-Process
  Stop-Process -Id $serveur.Id -ErrorAction SilentlyContinue
  if (Test-Path $log) { Get-Content $log -Encoding utf8 | Select-Object -Last 25 }
}
