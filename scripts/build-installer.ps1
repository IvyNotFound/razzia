# Builds the NSIS installer. Installs nothing: everything stays in target/ and scripts/node_modules/.
# -Trial: version allowed to make one real click. The file it produces then has "trial" in its name.
param([switch]$Trial)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/guard-trial.ps1" -Variable -Trial:$Trial
$root = Split-Path $PSScriptRoot
# Rust panic messages contain the paths of the sources, so the Windows user name.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$before = $env:RUSTFLAGS
$env:RUSTFLAGS = "$before --remap-path-prefix=$cargo=cargo --remap-path-prefix=$root=razzia".Trim()
Push-Location $PSScriptRoot
try {
  npm ci --no-audit --no-fund
  if ($LASTEXITCODE) { throw 'npm ci failed' }
  # The interface first: it is embedded in the program.
  Set-Location "$root/ui"
  npm ci --no-audit --no-fund
  if ($LASTEXITCODE) { throw 'npm ci failed in ui' }
  npm run build
  if ($LASTEXITCODE) { throw 'the interface build failed' }
  # An installer from an earlier build must not pass for this one.
  Remove-Item "$root/target/release/bundle/nsis/*.exe" -ErrorAction SilentlyContinue
  Set-Location "$root/src-tauri"
  node "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js" build --ci -- --locked
  if ($LASTEXITCODE) { throw 'the build failed' }
  # Tauri hides the makensis warnings: a text missing from a language would be shown empty.
  # `choowHowToInstall` is an old name that Tauri leaves empty on purpose.
  $nsi = "$root/target/release/nsis/x64"
  $warnings = & (Get-Item "$root/target/.tauri/NSIS-*/makensis.exe").FullName -INPUTCHARSET UTF8 -V2 "$nsi/installer.nsi"
  if ($LASTEXITCODE) { throw 'makensis failed' }
  Remove-Item "$nsi/nsis-output.exe"
  $missing = @($warnings | Select-String '^\s+6040: (?!LangString "choowHowToInstall")' | ForEach-Object Line)
  if ($missing) { throw "text missing from the installer: $($missing -join '; ')" }
  if ($Trial) {
    # Final suffix: CI only publishes "*-setup.exe".
    Get-ChildItem "$root/target/release/bundle/nsis/*-setup.exe" | Rename-Item -NewName { "$($_.BaseName)-trial.exe" }
  }
}
finally { Pop-Location; $env:RUSTFLAGS = $before }
Get-ChildItem "$root/target/release/bundle/nsis/*.exe" |
  ForEach-Object { '{0}: {1:n2} MB' -f $_.Name, ($_.Length / 1MB) }
