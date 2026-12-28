# Creates, only once, the key that signs Razzia's updates. To be run by the author, on their own PC, in
# their terminal: Tauri's tool asks for the password, which never goes through a script.
# The private key never goes into the repository, CI or a message.
param([string]$Key = "$HOME\.razzia\razzia.key")
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS) { throw 'The real key is not created in CI.' }
$Key = [IO.Path]::GetFullPath($Key)
$folder = Split-Path $Key
if (Test-Path $Key) { throw "A key already exists: $Key. Replacing it would cut the updates of installed versions." }
$null = New-Item $folder -ItemType Directory -Force
git -C $folder rev-parse --show-toplevel 2>$null | Out-Null
if ($LASTEXITCODE -eq 0) { throw "$folder is in a git repository. Choose another folder with -Key." }

$tauri = "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js"
if (-not (Test-Path $tauri)) {
  Push-Location $PSScriptRoot
  try { npm ci --no-audit --no-fund } finally { Pop-Location }
  if ($LASTEXITCODE) { throw 'npm ci failed' }
}
Write-Host 'Choose a long password and save it in your password manager. Nothing is shown while you type.' -ForegroundColor Yellow
node $tauri signer generate -w $Key | Out-Null
if ($LASTEXITCODE -or -not (Test-Path $Key)) { throw 'the key was not created' }

# A key without a password would sign for anyone who copies the file.
$sample = New-TemporaryFile
try {
  node $tauri signer sign -f $Key --password= $sample *> $null
  $open = $LASTEXITCODE -eq 0
}
finally { Remove-Item $sample, "$sample.sig" -ErrorAction SilentlyContinue }
if ($open) {
  Remove-Item $Key, "$Key.pub"
  throw 'The password was empty: key deleted. Run again and choose one.'
}
# Readable by this Windows account only.
icacls $Key /inheritance:r /grant:r "$([Security.Principal.WindowsIdentity]::GetCurrent().Name):F" | Out-Null

Write-Host "`nPrivate key: $Key" -ForegroundColor Green
Write-Host 'Do this now: copy it to two places outside this PC. Without it or its password, no installed version will ever update again.' -ForegroundColor Yellow
Write-Host "`nPublic key, the only thing to hand over:"
Get-Content "$Key.pub" -Raw
