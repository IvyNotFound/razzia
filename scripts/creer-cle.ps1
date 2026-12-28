# Crée, une seule fois, la clé qui signe les mises à jour de razzia. À lancer par l'auteur, sur son PC,
# dans son terminal : le mot de passe est demandé par l'outil de Tauri et ne passe par aucun script.
# La clé privée ne va jamais dans le dépôt, la CI ou un message.
param([string]$Cle = "$HOME\.razzia\razzia.key")
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS) { throw 'La vraie clé ne se crée pas en CI.' }
$Cle = [IO.Path]::GetFullPath($Cle)
$dossier = Split-Path $Cle
if (Test-Path $Cle) { throw "Une clé existe déjà : $Cle. La remplacer couperait les mises à jour des versions installées." }
$null = New-Item $dossier -ItemType Directory -Force
git -C $dossier rev-parse --show-toplevel 2>$null | Out-Null
if ($LASTEXITCODE -eq 0) { throw "$dossier est dans un dépôt git. Choisir un autre dossier avec -Cle." }

$tauri = "$PSScriptRoot/node_modules/@tauri-apps/cli/tauri.js"
if (-not (Test-Path $tauri)) {
  Push-Location $PSScriptRoot
  try { npm ci --no-audit --no-fund } finally { Pop-Location }
  if ($LASTEXITCODE) { throw 'npm ci a échoué' }
}
Write-Host 'Choisissez un mot de passe long, et notez-le dans votre gestionnaire de mots de passe. Rien ne s''affiche pendant la saisie.' -ForegroundColor Yellow
node $tauri signer generate -w $Cle | Out-Null
if ($LASTEXITCODE -or -not (Test-Path $Cle)) { throw "la clé n'a pas été créée" }

# Une clé sans mot de passe signerait pour quiconque copie le fichier.
$essai = New-TemporaryFile
try {
  node $tauri signer sign -f $Cle --password= $essai *> $null
  $ouverte = $LASTEXITCODE -eq 0
}
finally { Remove-Item $essai, "$essai.sig" -ErrorAction SilentlyContinue }
if ($ouverte) {
  Remove-Item $Cle, "$Cle.pub"
  throw 'Le mot de passe était vide : clé supprimée. Relancer et en choisir un.'
}
# Lisible par ce compte Windows seulement.
icacls $Cle /inheritance:r /grant:r "$([Security.Principal.WindowsIdentity]::GetCurrent().Name):F" | Out-Null

Write-Host "`nClé privée : $Cle" -ForegroundColor Green
Write-Host 'À faire maintenant : la copier à deux endroits hors de ce PC. Sans elle ou sans son mot de passe, plus aucune version installée ne pourra se mettre à jour.' -ForegroundColor Yellow
Write-Host "`nClé publique, la seule chose à transmettre :"
Get-Content "$Cle.pub" -Raw
