# Construit l'installateur NSIS. N'installe rien : tout reste dans target/ et scripts/node_modules/.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $PSScriptRoot
try {
  npm ci --no-audit --no-fund
  if ($LASTEXITCODE) { throw 'npm ci a échoué' }
  Set-Location "$root/src-tauri"
  node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" build --ci -- --locked
  if ($LASTEXITCODE) { throw 'le build a échoué' }
}
finally { Pop-Location }
Get-ChildItem "$root/target/release/bundle/nsis/*.exe" |
  ForEach-Object { '{0} : {1:n2} Mo' -f $_.Name, ($_.Length / 1MB) }
