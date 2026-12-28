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

npm ci --prefix $PSScriptRoot --no-audit --no-fund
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
