# After a publication: is what installed versions will find really this version, signed by the right key?
# Read only, installs nothing.
#   ./scripts/verify-release.ps1 1.0.1
param([Parameter(Mandatory)][string]$Version, [string]$Address = 'https://github.com/IvyNotFound/razzia/releases/latest/download')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$tmp = New-Item (Join-Path ([IO.Path]::GetTempPath()) "razzia-release-$PID") -ItemType Directory
try {
  # Same address as the application: GitHub redirects it to the release marked "latest".
  try { Invoke-WebRequest "$Address/latest.json" -OutFile "$tmp/latest.json" }
  catch { throw "latest.json not found: no release published, or file not attached ($($_.Exception.Message))" }
  $manifest = Get-Content "$tmp/latest.json" -Raw | ConvertFrom-Json
  if ($manifest.version -ne $Version) { throw "`"latest`" points to $($manifest.version), not to $Version. On GitHub, edit release $Version and tick `"Set as the latest release`"." }
  Write-Output "ok: `"latest`" points to $Version"

  $target = $manifest.platforms.'windows-x86_64'
  $name = Split-Path $target.url -Leaf
  Invoke-WebRequest $target.url -OutFile "$tmp/$name"
  Set-Content "$tmp/signature" $target.signature -NoNewline
  $conf = Get-Content "$PSScriptRoot/../src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
  Set-Content "$tmp/key.pub" $conf.plugins.updater.pubkey -NoNewline
  node "$PSScriptRoot/verify-signature.mjs" "$tmp/key.pub" "$tmp/$name" "$tmp/signature" $Version
  if ($LASTEXITCODE) { throw 'installed versions would refuse this file' }

  Invoke-WebRequest "$Address/SHA256SUMS" -OutFile "$tmp/SHA256SUMS"
  $digest = (Get-FileHash "$tmp/$name" -Algorithm SHA256).Hash.ToLowerInvariant()
  if ((Get-Content "$tmp/SHA256SUMS" -Raw).Trim() -ne "$digest  $name") { throw 'SHA256SUMS does not match the file' }
  Write-Output "ok: $name, $digest"
}
finally { Remove-Item $tmp -Recurse -Force }
