# Prépare une release : construit, signe, vérifie, puis dépose un BROUILLON sur GitHub. Ne publie rien :
# l'auteur relit le brouillon et le publie lui-même. Le mot de passe de la clé est demandé ici.
#
# -Publier : tout en une fois, à lancer par l'auteur. Le mot de passe est pris dans le presse-papiers,
# vidé aussitôt, et essayé avant de construire. Attend la CI de main, publie, puis relit la release.
param(
  [string]$Cle = "$HOME\.razzia\razzia.key",
  # Notes de la version, en Markdown.
  [string]$Notes,
  # S'arrête avant GitHub : tout reste dans target/publication/.
  [switch]$SansBrouillon,
  [switch]$Publier
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$conf = Get-Content "$root/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
$publique = $conf.plugins.updater.pubkey
$version = [regex]::Match((Get-Content "$root/Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$tag = "v$version"
$depot = 'IvyNotFound/razzia'
$Cle = [IO.Path]::GetFullPath($Cle)

# --- Avant de construire, tout ce qui peut faire renoncer.
# La CI n'essaie que le chemin sans GitHub, avec une clé jetable.
if ($env:GITHUB_ACTIONS -and -not $SansBrouillon) { throw 'La signature se fait sur le PC de l''auteur, jamais en CI.' }
# `npm ci` et la construction exécutent du code tiers, qui lirait l'environnement : aucun secret n'y est
# avant la signature. La CI fournit ainsi son mot de passe jetable, retiré aussitôt.
$secrets = 'TAURI_SIGNING_PRIVATE_KEY', 'TAURI_SIGNING_PRIVATE_KEY_PATH', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD'
$definis = @($secrets | Where-Object { Test-Path "Env:$_" })
if ($definis -and -not $env:GITHUB_ACTIONS) { throw "à retirer de l'environnement avant de publier : $($definis -join ', ')" }
$motDePasse = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
if ($Publier) {
  if ($SansBrouillon) { throw '-Publier et -SansBrouillon se contredisent.' }
  $motDePasse = "$(Get-Clipboard -Raw)".Trim("`r", "`n")
  Set-Clipboard -Value ' '
  if (-not $motDePasse.Trim() -or $motDePasse.Contains("`n")) { throw 'Le presse-papiers ne contient pas de mot de passe : le copier, puis relancer.' }
}
$definis | ForEach-Object { Remove-Item "Env:$_" }
& "$PSScriptRoot/garde-essai.ps1" -Sources
if (-not $publique) { throw 'Pas de clé publique dans tauri.conf.json : les versions publiées ne pourraient jamais se mettre à jour.' }
if (-not (Test-Path $Cle)) { throw "clé introuvable : $Cle" }
if ($Cle.StartsWith([IO.Path]::GetFullPath($root), 'OrdinalIgnoreCase')) { throw 'La clé privée est dans le dépôt : la déplacer.' }
if ($Notes -and -not (Test-Path $Notes)) { throw "notes introuvables : $Notes" }
if (git -C $root status --porcelain) { throw 'Des fichiers ne sont pas validés : la release ne correspondrait à aucun commit.' }
$commit = git -C $root rev-parse HEAD
if (-not $SansBrouillon) {
  gh auth status *> $null
  if ($LASTEXITCODE) { throw 'gh n''est pas connecté à GitHub.' }
  # Le dépôt public, quel que soit celui que désigne `origin` ici.
  $adresse = "https://github.com/$depot"
  $main = (git ls-remote $adresse refs/heads/main) -split '\s' | Select-Object -First 1
  if ($LASTEXITCODE -or -not $main) { throw 'branche main illisible sur GitHub' }
  if ($commit -ne $main) { throw "HEAD ($commit) n'est pas la branche main de GitHub ($main)" }
  $fin = (Get-Date).AddMinutes(60)
  do {
    $ci = gh run list --repo $depot --workflow ci.yml --branch main --commit $commit --limit 1 --json status,conclusion --jq '.[0] | .status + " " + .conclusion'
    $attendre = $Publier -and -not $LASTEXITCODE -and $ci -match '^(queued|in_progress|waiting|pending|requested) ' -and (Get-Date) -lt $fin
    if ($attendre) { Write-Host "$(Get-Date -Format HH:mm) : la CI de la $version tourne encore, j'attends."; Start-Sleep -Seconds 60 }
  } while ($attendre)
  if ($LASTEXITCODE -or $ci -ne 'completed success') { throw "la CI de ce commit n'est pas verte : $(if ($ci) { $ci } else { 'aucune exécution' })" }
  if (git ls-remote --tags $adresse "refs/tags/$tag") { throw "la version $version est déjà publiée" }
  $releases = gh release list --repo $depot --limit 100 --json tagName --jq '.[].tagName'
  if ($LASTEXITCODE) { throw 'releases illisibles sur GitHub' }
  if ($releases -contains $tag) { throw "un brouillon $tag existe déjà : le supprimer d'abord sur GitHub" }
}

$tauri = "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js"
if ($Publier) {
  # Un mot de passe faux se découvre maintenant, pas après la construction.
  $essai = New-TemporaryFile
  try {
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $motDePasse
    node $tauri signer sign -f $Cle $essai *> $null
    if ($LASTEXITCODE) { throw 'Le mot de passe copié n''ouvre pas la clé. Rien n''a été construit ni publié.' }
  }
  finally { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD; Remove-Item $essai, "$essai.sig" -ErrorAction SilentlyContinue }
  Write-Host 'Mot de passe correct. Le presse-papiers est vidé.' -ForegroundColor Green
}

& "$PSScriptRoot/installateur.ps1"
# Le nom exact du fichier : l'adresse d'une release distingue les majuscules.
$source = Get-ChildItem "$root/target/release/bundle/nsis/*_${version}_x64-setup.exe"
if (@($source).Count -ne 1) { throw 'installateur introuvable' }

$sortie = "$root/target/publication"
Remove-Item $sortie -Recurse -Force -ErrorAction SilentlyContinue
$null = New-Item $sortie -ItemType Directory
$setup = (Copy-Item $source $sortie -PassThru).FullName

node "$PSScriptRoot/licences.mjs" "$sortie/LICENCES.txt"
if ($LASTEXITCODE) { throw 'liste des licences incomplète' }

# --- Signature. Le mot de passe ne vit que dans l'environnement de cette seule commande.
if (-not $motDePasse) { $motDePasse = Read-Host 'Mot de passe de la clé' -MaskInput }
try {
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $motDePasse
  node $tauri signer sign -f $Cle --app-version $version $setup | Out-Null
  if ($LASTEXITCODE) { throw 'signature impossible : mot de passe ou clé incorrects' }
}
finally { Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD; $motDePasse = $null }

# Avec la clé publique livrée dans le programme, pas celle qui accompagne la clé privée.
$cleLivree = New-TemporaryFile
try {
  Set-Content $cleLivree $publique -NoNewline
  node "$PSScriptRoot/verifier-signature.mjs" $cleLivree $setup "$setup.sig" $version
  if ($LASTEXITCODE) { throw 'Cette clé n''est pas celle que razzia attend : les versions installées refuseraient la mise à jour.' }
}
finally { Remove-Item $cleLivree }

$nom = Split-Path $setup -Leaf
[ordered]@{
  version   = $version
  pub_date  = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
  platforms = @{ 'windows-x86_64' = [ordered]@{
      signature = (Get-Content "$setup.sig" -Raw).Trim()
      url       = "https://github.com/$depot/releases/download/$tag/$nom"
    } }
} | ConvertTo-Json -Depth 4 | Set-Content "$sortie/latest.json" -Encoding utf8NoBOM
$empreinte = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content "$sortie/SHA256SUMS" "$empreinte  $nom`n" -NoNewline -Encoding utf8NoBOM
Remove-Item "$setup.sig"
Get-ChildItem $sortie | ForEach-Object { '{0} : {1:n0} octets' -f $_.Name, $_.Length }
"SHA-256 : $empreinte"
if ($SansBrouillon) { return "Rien envoyé. Fichiers dans $sortie" }

$texte = if ($Notes) { Get-Content $Notes -Raw } else { "Razzia $version" }
$fichierNotes = New-TemporaryFile
try {
  Set-Content $fichierNotes "$($texte.TrimEnd())`n`nSHA-256 ``$nom`` : ``$empreinte``" -Encoding utf8NoBOM
  gh release create $tag --repo $depot --draft --target $commit --title "Razzia $version" --notes-file $fichierNotes $setup "$sortie/latest.json" "$sortie/SHA256SUMS" "$sortie/LICENCES.txt"
  if ($LASTEXITCODE) { throw 'brouillon non créé' }
}
finally { Remove-Item $fichierNotes }
if ($Publier) {
  gh release edit $tag --repo $depot --draft=false --latest
  if ($LASTEXITCODE) { throw 'brouillon créé, mais non publié' }
  # GitHub met parfois quelques secondes à servir la nouvelle version.
  for ($i = 1; ; $i++) {
    try { & "$PSScriptRoot/verifier-release.ps1" $version; break }
    catch { if ($i -ge 6) { throw }; Start-Sleep -Seconds 10 }
  }
  Write-Host "`nRazzia $version est publiée et vérifiée : https://github.com/$depot/releases/tag/$tag" -ForegroundColor Green
  return
}
Write-Host "`nBrouillon prêt, rien n'est publié. À relire puis publier à la main : https://github.com/$depot/releases`nEnsuite, vérifier : ./scripts/verifier-release.ps1 $version" -ForegroundColor Green
