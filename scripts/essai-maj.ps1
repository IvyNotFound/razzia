# Vraie mise à jour, d'une version installée à la suivante, avec une clé jetable et un serveur local.
# Installe et lance razzia, et valide des fichiers modifiés : machine jetable (CI) seulement.
param([int]$Port = 8765)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'Installe razzia et modifie le dépôt : en CI seulement.' }
$root = Split-Path $PSScriptRoot
$tmp = New-Item "$env:RUNNER_TEMP/maj" -ItemType Directory -Force
$app = "$env:LOCALAPPDATA\razzia"
$data = "$env:LOCALAPPDATA\io.github.ivynotfound.razzia"
$log = "$data\journaux\razzia.log"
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
function Get-Demarrages([string]$Version) {
  @(Select-String $log -Pattern "démarrage version=`"$([regex]::Escape($Version))`"" -Encoding utf8 -ErrorAction SilentlyContinue).Count
}

# Par son nom, comme un lecteur d'écran. La machine de CI est en anglais.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
function Invoke-Bouton([string]$Nom) {
  $A = [Windows.Automation.AutomationElement]
  $et = { param($x, $y) [Windows.Automation.AndCondition]::new($x, $y) }
  $est = { param($quoi, $valeur) [Windows.Automation.PropertyCondition]::new($quoi, $valeur) }
  $fenetre = & $et (& $est $A::NameProperty 'razzia') (& $est $A::ProcessIdProperty (Get-Process razzia).Id)
  $bouton = & $et (& $est $A::NameProperty $Nom) (& $est $A::ControlTypeProperty ([Windows.Automation.ControlType]::Button))
  for ($i = 0; $i -lt 60; $i++) {
    $trouve = $A::RootElement.FindFirst('Children', $fenetre)?.FindFirst('Descendants', $bouton)
    if ($trouve) {
      $trouve.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
      return Write-Output "ok : clic sur « $Nom »"
    }
    Start-Sleep -Milliseconds 500
  }
  throw "ÉCHEC : bouton « $Nom » introuvable"
}

Push-Location $PSScriptRoot
npm ci --no-audit --no-fund
Pop-Location
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [guid]::NewGuid().ToString()
node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" signer generate --ci -p $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -w "$tmp/essai.key" | Out-Null
if ($LASTEXITCODE) { throw 'clé jetable non créée' }

# --- Version installée : la livrée, à la clé et à l'adresse près.
$conf = "$root/src-tauri/tauri.conf.json"
$json = Get-Content $conf -Raw | ConvertFrom-Json -AsHashtable
$json.plugins.updater.pubkey = Get-Content "$tmp/essai.key.pub" -Raw
$json.plugins.updater.endpoints = @("http://127.0.0.1:$Port/latest.json")
$json.plugins.updater.dangerousInsecureTransportProtocol = $true
$json | ConvertTo-Json -Depth 20 | Set-Content $conf -Encoding utf8NoBOM
Save-Commit 'essai : clé jetable'
$actuelle = [regex]::Match((Get-Content "$root/Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
& "$PSScriptRoot/installateur.ps1"
Copy-Item "$root/target/release/bundle/nsis/*-setup.exe" "$tmp/actuelle.exe"

# --- Version suivante, par le vrai script de publication, arrêté avant GitHub.
$cargo = Get-Content "$root/Cargo.toml" -Raw
Set-Content "$root/Cargo.toml" ($cargo -replace '(?m)^version = "[^"]+"', "version = `"$suivante`"") -NoNewline
cargo update --workspace --offline --manifest-path "$root/Cargo.toml"
if ($LASTEXITCODE) { throw 'Cargo.lock non mis à jour' }
Save-Commit 'essai : version suivante'
& "$PSScriptRoot/publier.ps1" -Cle "$tmp/essai.key" -SansBrouillon
$publication = "$root/target/publication"
$manifeste = Get-Content "$publication/latest.json" -Raw | ConvertFrom-Json
$plateforme = $manifeste.platforms.'windows-x86_64'
Assert "latest.json annonce $suivante et vise la release GitHub" ($manifeste.version -eq $suivante -and $plateforme.url -eq "https://github.com/IvyNotFound/razzia/releases/download/v$suivante/razzia_${suivante}_x64-setup.exe")
$empreinte = (Get-FileHash "$publication/razzia_${suivante}_x64-setup.exe").Hash.ToLowerInvariant()
Assert 'SHA256SUMS correspond au fichier' ((Get-Content "$publication/SHA256SUMS" -Raw).StartsWith($empreinte))

# --- Serveur local : le même latest.json, à l'adresse du fichier près. Elle n'est pas signée, le fichier l'est.
$plateforme.url = "http://127.0.0.1:$Port/razzia_${suivante}_x64-setup.exe"
$manifeste | ConvertTo-Json -Depth 5 | Set-Content "$publication/latest.json" -Encoding utf8NoBOM
$code = @'
const { createServer } = require("node:http"), { readFile } = require("node:fs"), { basename, join } = require("node:path");
const [folder, port] = process.argv.slice(1);
createServer((ask, answer) => readFile(join(folder, basename(ask.url)), (error, file) => {
  console.log(ask.url);
  answer.writeHead(error ? 404 : 200, { "content-length": file?.length ?? 0 });
  // L'installateur arrive lentement : le temps de fermer la fenêtre pendant le téléchargement.
  setTimeout(() => answer.end(file), ask.url.endsWith(".exe") ? 6000 : 0);
})).listen(+port, "127.0.0.1");
'@
Set-Content "$tmp/serveur.cjs" $code
$serveur = Start-Process node "`"$tmp/serveur.cjs`" `"$publication`" $Port" -PassThru -WindowStyle Hidden -RedirectStandardOutput "$tmp/requetes.txt"

try {
  # --- Un utilisateur installé : réglages, session et démarrage avec Windows.
  if ((Test-Path $app) -or (Test-Path $data)) { throw 'razzia est déjà installé ici : essai refusé.' }
  Start-Process "$tmp/actuelle.exe" '/S' -Wait
  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For 'premier démarrage' 30 { Test-Path "$data/razzia.db" }
  Start-Sleep -Seconds 2
  Get-Process razzia | Stop-Process
  Start-Sleep -Seconds 1
  node --no-warnings "$PSScriptRoot/couper-boutiques.cjs" "$data/razzia.db"
  if ($LASTEXITCODE) { throw 'réglages non écrits' }
  $null = New-Item "$data/sessions/epic" -ItemType Directory -Force
  Set-Content "$data/sessions/epic/temoin" 'session'
  $lire = 'const { DatabaseSync } = require("node:sqlite"); const db = new DatabaseSync(process.argv[1], { readOnly: true }); console.log(JSON.stringify(db.prepare("SELECT value FROM setting WHERE key = ?").get("settings")));'
  $reglages = node --no-warnings -e $lire "$data/razzia.db"

  Start-Process "$app/razzia.exe" '--hidden'
  Wait-For "version $actuelle lancée" 30 { (Get-Demarrages $actuelle) -ge 2 }
  $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
  Wait-For 'démarrage avec Windows inscrit' 10 { $null -ne (Get-ItemProperty $run).razzia }

  # --- La recherche du démarrage trouve la version, et ne télécharge rien.
  Wait-For "version $suivante trouvée au démarrage" 60 { Select-String $log -Pattern "recherche de mise à jour version=.*$([regex]::Escape($suivante))" -Encoding utf8 -Quiet }
  Start-Sleep -Seconds 5
  $demandes = @(Get-Content "$tmp/requetes.txt")
  Assert "rien n'est téléchargé sans un clic ($($demandes -join ', '))" ($demandes.Count -eq 1 -and $demandes[0] -eq '/latest.json')

  # --- L'utilisateur ouvre la fenêtre, clique sur le vrai bouton, puis ferme la fenêtre.
  Start-Process "$app/razzia.exe" -Wait
  Invoke-Bouton 'Update'
  Wait-For 'téléchargement commencé' 10 { @(Get-Content "$tmp/requetes.txt") -match '\.exe$' }
  Invoke-Bouton 'Close'
  $ouvertures = @(Select-String $log -Pattern 'fenêtre prête' -Encoding utf8).Count

  Wait-For "version $suivante relancée toute seule" 90 { (Get-Demarrages $suivante) -ge 1 }
  Start-Sleep -Seconds 5
  Assert 'une seule instance' (@(Get-Process razzia).Count -eq 1)
  Assert 'arrêt annoncé par le module' ([bool](Select-String $log -Pattern 'arrêt pour mise à jour' -Encoding utf8 -Quiet))
  Assert 'revenue cachée' (@(Select-String $log -Pattern 'fenêtre prête' -Encoding utf8).Count -eq $ouvertures)
  Assert 'le programme installé est le nouveau' ((Get-Item "$app/razzia.exe").VersionInfo.ProductVersion -eq $suivante)
  Assert 'réglages gardés' ((node --no-warnings -e $lire "$data/razzia.db") -eq $reglages)
  Assert 'session gardée' ((Get-Content "$data/sessions/epic/temoin") -eq 'session')
  Assert 'démarrage avec Windows gardé' ((Get-ItemProperty $run).razzia -eq "`"$app\razzia.exe`" --hidden")
  Write-Output 'Mise à jour réussie, rien de perdu.'
}
finally {
  Get-Process razzia -ErrorAction SilentlyContinue | Stop-Process
  Stop-Process -Id $serveur.Id -ErrorAction SilentlyContinue
  if (Test-Path $log) { Get-Content $log -Encoding utf8 | Select-Object -Last 25 }
}
