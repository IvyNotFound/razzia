# Après une publication : ce que les versions installées vont trouver est-il bien cette version, signée
# par la bonne clé ? Lecture seule, sans rien installer.
#   ./scripts/verifier-release.ps1 1.0.1
param([Parameter(Mandatory)][string]$Version, [string]$Adresse = 'https://github.com/IvyNotFound/razzia/releases/latest/download')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$tmp = New-Item (Join-Path ([IO.Path]::GetTempPath()) "razzia-release-$PID") -ItemType Directory
try {
  # La même adresse que l'application : GitHub la redirige vers la release marquée « latest ».
  try { Invoke-WebRequest "$Adresse/latest.json" -OutFile "$tmp/latest.json" }
  catch { throw "latest.json introuvable : aucune release publiée, ou fichier non joint ($($_.Exception.Message))" }
  $manifeste = Get-Content "$tmp/latest.json" -Raw | ConvertFrom-Json
  if ($manifeste.version -ne $Version) { throw "« latest » vise la $($manifeste.version), pas la $Version. Sur GitHub, modifier la release $Version et cocher « Set as the latest release »." }
  Write-Output "ok : « latest » vise la $Version"

  $cible = $manifeste.platforms.'windows-x86_64'
  $nom = Split-Path $cible.url -Leaf
  Invoke-WebRequest $cible.url -OutFile "$tmp/$nom"
  Set-Content "$tmp/signature" $cible.signature -NoNewline
  $conf = Get-Content "$PSScriptRoot/../src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
  Set-Content "$tmp/cle.pub" $conf.plugins.updater.pubkey -NoNewline
  node "$PSScriptRoot/verifier-signature.mjs" "$tmp/cle.pub" "$tmp/$nom" "$tmp/signature" $Version
  if ($LASTEXITCODE) { throw 'les versions installées refuseraient ce fichier' }

  Invoke-WebRequest "$Adresse/SHA256SUMS" -OutFile "$tmp/SHA256SUMS"
  $empreinte = (Get-FileHash "$tmp/$nom" -Algorithm SHA256).Hash.ToLowerInvariant()
  if ((Get-Content "$tmp/SHA256SUMS" -Raw).Trim() -ne "$empreinte  $nom") { throw 'SHA256SUMS ne correspond pas au fichier' }
  Write-Output "ok : $nom, $empreinte"
}
finally { Remove-Item $tmp -Recurse -Force }
