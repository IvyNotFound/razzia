# Construit l'installateur NSIS. N'installe rien : tout reste dans target/ et scripts/node_modules/.
$ErrorActionPreference = 'Stop'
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
  Set-Location "$root/src-tauri"
  node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" build --ci -- --locked
  if ($LASTEXITCODE) { throw 'le build a échoué' }
}
finally { Pop-Location; $env:RUSTFLAGS = $avant }
Get-ChildItem "$root/target/release/bundle/nsis/*.exe" |
  ForEach-Object { '{0} : {1:n2} Mo' -f $_.Name, ($_.Length / 1MB) }
