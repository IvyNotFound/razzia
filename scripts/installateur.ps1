# Construit l'installateur NSIS. N'installe rien : tout reste dans target/ et scripts/node_modules/.
# -Essai : version qui a le droit à un clic réel. Le fichier produit porte alors « essai » dans son nom.
param([switch]$Essai)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/garde-essai.ps1" -Variable -Essai:$Essai
$root = Split-Path $PSScriptRoot
# Les messages de panique de Rust contiennent les chemins des sources, donc le nom de session Windows.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$avant = $env:RUSTFLAGS
$env:RUSTFLAGS = "$avant --remap-path-prefix=$cargo=cargo --remap-path-prefix=$root=razzia".Trim()
Push-Location $PSScriptRoot
try {
  npm ci --no-audit --no-fund
  if ($LASTEXITCODE) { throw 'npm ci a échoué' }
  # L'interface d'abord : elle est embarquée dans l'exécutable.
  Set-Location "$root/ui"
  npm ci --no-audit --no-fund
  if ($LASTEXITCODE) { throw 'npm ci a échoué dans ui' }
  npm run build
  if ($LASTEXITCODE) { throw "le build de l'interface a échoué" }
  # Un installateur d'un build précédent ne doit pas passer pour celui-ci.
  Remove-Item "$root/target/release/bundle/nsis/*.exe" -ErrorAction SilentlyContinue
  Set-Location "$root/src-tauri"
  node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" build --ci -- --locked
  if ($LASTEXITCODE) { throw 'le build a échoué' }
  # Tauri tait les avertissements de makensis : un texte absent d'une langue s'afficherait vide.
  # `choowHowToInstall` est un ancien nom que Tauri laisse vide exprès.
  $nsi = "$root/target/release/nsis/x64"
  $avis = & (Get-Item "$root/target/.tauri/NSIS-*/makensis.exe").FullName -INPUTCHARSET UTF8 -V2 "$nsi/installer.nsi"
  if ($LASTEXITCODE) { throw 'makensis a échoué' }
  Remove-Item "$nsi/nsis-output.exe"
  $absents = @($avis | Select-String '^\s+6040: (?!LangString "choowHowToInstall")' | ForEach-Object Line)
  if ($absents) { throw "texte absent de l'installateur : $($absents -join ' ; ')" }
  if ($Essai) {
    # Suffixe final : la CI ne publie que « *-setup.exe ».
    Get-ChildItem "$root/target/release/bundle/nsis/*-setup.exe" | Rename-Item -NewName { "$($_.BaseName)-essai.exe" }
  }
}
finally { Pop-Location; $env:RUSTFLAGS = $avant }
Get-ChildItem "$root/target/release/bundle/nsis/*.exe" |
  ForEach-Object { '{0} : {1:n2} Mo' -f $_.Name, ($_.Length / 1MB) }
