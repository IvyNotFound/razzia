# Prepares a release: builds, signs, verifies, then leaves a DRAFT on GitHub. Publishes nothing: the
# author reads the draft and publishes it. The password of the key is asked here.
#
# -Publish: everything at once, to be run by the author. The password is taken from the clipboard, which
# is emptied at once, and tried before building. Waits for the CI of main, publishes, then checks the release.
param(
  [string]$Key = "$HOME\.razzia\razzia.key",
  # Release notes, in Markdown.
  [string]$Notes,
  # Stops before GitHub: everything stays in target/publication/.
  [switch]$NoDraft,
  [switch]$Publish
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$conf = Get-Content "$root/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
$publicKey = $conf.plugins.updater.pubkey
$version = [regex]::Match((Get-Content "$root/Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$tag = "v$version"
$repo = 'IvyNotFound/razzia'
$Key = [IO.Path]::GetFullPath($Key)

# --- Before building, every reason to give up.
# CI only tries the path without GitHub, with a disposable key.
if ($env:GITHUB_ACTIONS -and -not $NoDraft) { throw 'Signing happens on the author''s PC, never in CI.' }
# `npm ci` and the build run third-party code, which could read the environment: no secret is there
# before signing. CI passes its disposable password this way, and it is removed at once.
$secrets = 'TAURI_SIGNING_PRIVATE_KEY', 'TAURI_SIGNING_PRIVATE_KEY_PATH', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD'
$defined = @($secrets | Where-Object { Test-Path "Env:$_" })
if ($defined -and -not $env:GITHUB_ACTIONS) { throw "remove from the environment before publishing: $($defined -join ', ')" }
$password = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
if ($Publish) {
  if ($NoDraft) { throw '-Publish and -NoDraft contradict each other.' }
  $password = "$(Get-Clipboard -Raw)".Trim("`r", "`n")
  Set-Clipboard -Value ' '
  if (-not $password.Trim() -or $password.Contains("`n")) { throw 'The clipboard does not contain a password: copy it, then run again.' }
}
$defined | ForEach-Object { Remove-Item "Env:$_" }
& "$PSScriptRoot/guard-trial.ps1" -Sources
if (-not $publicKey) { throw 'No public key in tauri.conf.json: published versions could never update.' }
if (-not (Test-Path $Key)) { throw "key not found: $Key" }
if ($Key.StartsWith([IO.Path]::GetFullPath($root), 'OrdinalIgnoreCase')) { throw 'The private key is in the repository: move it.' }
if ($Notes -and -not (Test-Path $Notes)) { throw "notes not found: $Notes" }
if (git -C $root status --porcelain) { throw 'Some files are not committed: the release would match no commit.' }
$commit = git -C $root rev-parse HEAD
if (-not $NoDraft) {
  gh auth status *> $null
  if ($LASTEXITCODE) { throw 'gh is not signed in to GitHub.' }
  # The public repository, whatever `origin` points to here.
  $address = "https://github.com/$repo"
  $main = (git ls-remote $address refs/heads/main) -split '\s' | Select-Object -First 1
  if ($LASTEXITCODE -or -not $main) { throw 'cannot read the main branch on GitHub' }
  if ($commit -ne $main) { throw "HEAD ($commit) is not the main branch on GitHub ($main)" }
  $deadline = (Get-Date).AddMinutes(60)
  do {
    $ci = gh run list --repo $repo --workflow ci.yml --branch main --commit $commit --limit 1 --json status,conclusion --jq '.[0] | .status + " " + .conclusion'
    $wait = $Publish -and -not $LASTEXITCODE -and $ci -match '^(queued|in_progress|waiting|pending|requested) ' -and (Get-Date) -lt $deadline
    if ($wait) { Write-Host "$(Get-Date -Format HH:mm): the CI of $version is still running, waiting."; Start-Sleep -Seconds 60 }
  } while ($wait)
  if ($LASTEXITCODE -or $ci -ne 'completed success') { throw "the CI of this commit is not green: $(if ($ci) { $ci } else { 'no run' })" }
  if (git ls-remote --tags $address "refs/tags/$tag") { throw "version $version is already published" }
  $releases = gh release list --repo $repo --limit 100 --json tagName --jq '.[].tagName'
  if ($LASTEXITCODE) { throw 'cannot read the releases on GitHub' }
  if ($releases -contains $tag) { throw "a draft $tag already exists: delete it on GitHub first" }
}

$tauri = "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js"
if ($Publish) {
  # A wrong password shows up now, not after the build.
  $sample = New-TemporaryFile
  try {
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $password
    node $tauri signer sign -f $Key $sample *> $null
    if ($LASTEXITCODE) { throw 'The copied password does not open the key. Nothing was built or published.' }
  }
  finally { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD; Remove-Item $sample, "$sample.sig" -ErrorAction SilentlyContinue }
  Write-Host 'Correct password. The clipboard is empty.' -ForegroundColor Green
}

& "$PSScriptRoot/build-installer.ps1"
# The exact file name: a release address is case-sensitive.
$source = Get-ChildItem "$root/target/release/bundle/nsis/*_${version}_x64-setup.exe"
if (@($source).Count -ne 1) { throw 'installer not found' }

$output = "$root/target/publication"
Remove-Item $output -Recurse -Force -ErrorAction SilentlyContinue
$null = New-Item $output -ItemType Directory
$setup = (Copy-Item $source $output -PassThru).FullName

node "$PSScriptRoot/licenses.mjs" "$output/LICENSES.txt"
if ($LASTEXITCODE) { throw 'incomplete list of licenses' }

# --- Signature. The password lives only in the environment of this single command.
if (-not $password) { $password = Read-Host 'Password of the key' -MaskInput }
try {
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $password
  node $tauri signer sign -f $Key --app-version $version $setup | Out-Null
  if ($LASTEXITCODE) { throw 'cannot sign: wrong password or key' }
}
finally { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD; $password = $null }

# With the public key shipped in the program, not the one next to the private key.
$shippedKey = New-TemporaryFile
try {
  Set-Content $shippedKey $publicKey -NoNewline
  node "$PSScriptRoot/verify-signature.mjs" $shippedKey $setup "$setup.sig" $version
  if ($LASTEXITCODE) { throw 'This is not the key Razzia expects: installed versions would refuse the update.' }
}
finally { Remove-Item $shippedKey }

$name = Split-Path $setup -Leaf
[ordered]@{
  version   = $version
  pub_date  = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
  platforms = @{ 'windows-x86_64' = [ordered]@{
      signature = (Get-Content "$setup.sig" -Raw).Trim()
      url       = "https://github.com/$repo/releases/download/$tag/$name"
    } }
} | ConvertTo-Json -Depth 4 | Set-Content "$output/latest.json" -Encoding utf8NoBOM
$digest = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content "$output/SHA256SUMS" "$digest  $name`n" -NoNewline -Encoding utf8NoBOM
Remove-Item "$setup.sig"
Get-ChildItem $output | ForEach-Object { '{0}: {1:n0} bytes' -f $_.Name, $_.Length }
"SHA-256: $digest"
if ($NoDraft) { return "Nothing sent. Files in $output" }

$text = if ($Notes) { Get-Content $Notes -Raw } else { "Razzia $version" }
$notesFile = New-TemporaryFile
try {
  Set-Content $notesFile "$($text.TrimEnd())`n`nSHA-256 ``$name``: ``$digest``" -Encoding utf8NoBOM
  gh release create $tag --repo $repo --draft --target $commit --title "Razzia $version" --notes-file $notesFile $setup "$output/latest.json" "$output/SHA256SUMS" "$output/LICENSES.txt"
  if ($LASTEXITCODE) { throw 'draft not created' }
}
finally { Remove-Item $notesFile }
if ($Publish) {
  gh release edit $tag --repo $repo --draft=false --latest
  if ($LASTEXITCODE) { throw 'draft created, but not published' }
  # GitHub sometimes takes a few seconds to serve the new version.
  for ($i = 1; ; $i++) {
    try { & "$PSScriptRoot/verify-release.ps1" $version; break }
    catch { if ($i -ge 6) { throw }; Start-Sleep -Seconds 10 }
  }
  Write-Host "`nRazzia $version is published and verified: https://github.com/$repo/releases/tag/$tag" -ForegroundColor Green
  return
}
Write-Host "`nDraft ready, nothing is published. Read it, then publish it by hand: https://github.com/$repo/releases`nThen verify: ./scripts/verify-release.ps1 $version" -ForegroundColor Green
