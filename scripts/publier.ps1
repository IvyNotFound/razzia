# Prépare une release : construit, signe, vérifie, puis dépose un BROUILLON sur GitHub. Ne publie rien :
# l'auteur relit le brouillon et le publie lui-même. Le mot de passe de la clé est demandé ici.
param(
  [string]$Cle = "$HOME\.razzia\razzia.key",
  # Notes de la version, en Markdown.
  [string]$Notes,
  # S'arrête avant GitHub : tout reste dans target/publication/.
  [switch]$SansBrouillon
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$conf = Get-Content "$root/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json
$publique = $conf.plugins.updater.pubkey
$version = [regex]::Match((Get-Content "$root/Cargo.toml" -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
$tag = "v$version"
if ($Cle) { $Cle = [IO.Path]::GetFullPath($Cle) }

# --- Avant de construire, tout ce qui peut faire renoncer.
# La CI n'essaie que le chemin sans GitHub, avec une clé jetable.
if ($env:GITHUB_ACTIONS -and -not $SansBrouillon) { throw 'La signature se fait sur le PC de l''auteur, jamais en CI.' }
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
  git -C $root fetch --quiet origin
  if (-not (git -C $root branch --remotes --contains $commit)) { throw 'Ce commit n''est pas sur GitHub.' }
  if (git -C $root ls-remote --tags origin "refs/tags/$tag") { throw "la version $version est déjà publiée" }
  if ((gh release list --limit 100 --json tagName --jq '.[].tagName') -contains $tag) { throw "un brouillon $tag existe déjà : le supprimer d'abord sur GitHub" }
}

& "$PSScriptRoot/installateur.ps1"
# Le nom exact du fichier : l'adresse d'une release distingue les majuscules.
$source = Get-ChildItem "$root/target/release/bundle/nsis/*_${version}_x64-setup.exe"
if (@($source).Count -ne 1) { throw 'installateur introuvable' }

$sortie = "$root/target/publication"
Remove-Item $sortie -Recurse -Force -ErrorAction SilentlyContinue
$null = New-Item $sortie -ItemType Directory
$setup = (Copy-Item $source $sortie -PassThru).FullName

# --- Signature. Le mot de passe ne vit que dans l'environnement de cette seule commande.
$tauri = "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js"
$avant = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
try {
  if (-not $avant) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Read-Host 'Mot de passe de la clé' -MaskInput }
  node $tauri signer sign -f $Cle --app-version $version $setup | Out-Null
  if ($LASTEXITCODE) { throw 'signature impossible : mot de passe ou clé incorrects' }
}
finally { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $avant }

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
      url       = "https://github.com/IvyNotFound/razzia/releases/download/$tag/$nom"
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
  gh release create $tag --draft --target $commit --title "Razzia $version" --notes-file $fichierNotes $setup "$sortie/latest.json" "$sortie/SHA256SUMS"
  if ($LASTEXITCODE) { throw 'brouillon non créé' }
}
finally { Remove-Item $fichierNotes }
Write-Host "`nBrouillon prêt, rien n'est publié. À relire puis publier à la main : https://github.com/IvyNotFound/razzia/releases" -ForegroundColor Green
