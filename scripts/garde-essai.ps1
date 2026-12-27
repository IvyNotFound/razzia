# RAZZIA_ESSAI, lu à la compilation, autorise un clic réel sur une offre. Une version livrée ne doit
# jamais le contenir. Tout ce qui s'en assure est ici : hors de ce fichier, de policy.rs et de la
# documentation, ce nom est interdit dans le dépôt.
#
#   -Sources              aucun fichier suivi ne nomme la variable
#   -Variable [-Essai]    la variable n'est définie que si l'essai est demandé
#   -Journal <fichier>    le programme qui a écrit ce journal refuse tout clic final
#   -Preuves              chaque contrôle ci-dessus échoue quand il le doit (CI seulement)
param([switch]$Sources, [switch]$Variable, [switch]$Essai, [string]$Journal, [switch]$Preuves, [string]$Depot = "$PSScriptRoot/..")
$ErrorActionPreference = 'Stop'

if ($Sources) {
  $trouves = @(git -C $Depot grep -I -i -l 'RAZZIA_ESSAI' -- ':!scripts/garde-essai.ps1' ':!crates/contracts/src/policy.rs' ':!docs/' ':!*.md')
  if ($LASTEXITCODE -gt 1) { throw 'recherche impossible dans le dépôt' }
  if ($trouves) { throw "variable d'essai nommée dans : $($trouves -join ', ')" }
  Write-Output "ok : aucun fichier du dépôt ne nomme la variable d'essai"
}

if ($Variable) {
  $definie = Test-Path Env:RAZZIA_ESSAI
  if ($definie -and -not $Essai) { throw "RAZZIA_ESSAI est défini : ce build pourrait faire un clic réel. Le retirer, ou demander l'essai avec -Essai." }
  if ($Essai -and -not $definie) { throw '-Essai demande RAZZIA_ESSAI=<boutique>:<référence>.' }
}

if ($Journal) {
  $lignes = @(Select-String -LiteralPath $Journal -Pattern 'politique=' -Encoding utf8 | ForEach-Object Line)
  if (-not $lignes) { throw "le programme n'annonce pas sa politique de clic" }
  # Libellé exact, jusqu'à la fin de la ligne, à chaque démarrage.
  $autres = @($lignes | Where-Object { $_ -cnotmatch ' INFO razzia_core::engine: clic final politique=aucun$' })
  if ($autres) { throw "politique de clic inattendue : $($autres[0])" }
  Write-Output "ok : politique=aucun, annoncé $($lignes.Count) fois"
}

if ($Preuves) {
  if (-not $env:GITHUB_ACTIONS) { throw 'Lance un programme : en CI seulement.' }
  function Test-Refus([string]$Quoi, [string]$Attendu, [scriptblock]$Action) {
    $erreur = $null
    try { $null = & $Action } catch { $erreur = "$_" }
    if ($null -eq $erreur) { throw "PREUVE MANQUÉE, accepté à tort : $Quoi" }
    if ($erreur -notlike "*$Attendu*") { throw "PREUVE MANQUÉE, refusé pour une autre raison : $Quoi : $erreur" }
    Write-Output "ok, refusé : $Quoi"
  }
  $garde = $PSCommandPath
  $tmp = New-Item (Join-Path ([IO.Path]::GetTempPath()) "razzia-garde-$PID") -ItemType Directory
  try {
    # 1. Sources, dans un dépôt jetable.
    $depot = New-Item "$tmp/depot" -ItemType Directory
    git -C $depot init -q
    New-Item "$depot/docs" -ItemType Directory | Out-Null
    Set-Content "$depot/docs/note.md" 'RAZZIA_ESSAI'
    git -C $depot add -A
    & $garde -Sources -Depot $depot
    foreach ($fichier in '.cargo/config.toml', 'scripts/construire.ps1', 'scripts/package.json', '.github/workflows/ci.yml', 'src-tauri/build.rs') {
      New-Item "$depot/$fichier" -ItemType File -Force -Value 'razzia_essai = "steam:1"' | Out-Null
      git -C $depot add -A
      Test-Refus "variable nommée dans $fichier" $fichier { & $garde -Sources -Depot $depot }
      git -C $depot rm -q -f $fichier
    }

    # 2. Construction de l'installateur.
    Test-Refus "-Essai sans variable" '-Essai demande' { & "$PSScriptRoot/installateur.ps1" -Essai }
    $env:RAZZIA_ESSAI = 'steam:1'
    Test-Refus 'installateur construit avec la variable, sans -Essai' 'clic réel' { & "$PSScriptRoot/installateur.ps1" }
    & $garde -Variable -Essai

    # 3. Journaux fabriqués.
    $debut = '2026-12-27T21:06:33.876300Z  INFO razzia_core::engine: clic final politique='
    foreach ($cas in @(
        @('journal sans annonce', "n'annonce pas", @('2026-12-27T21:06:33.876300Z  INFO razzia: démarrage version="0.1.0"')),
        @('politique=tous', 'inattendue', @("${debut}tous")),
        @('politique=seulement', 'inattendue', @("${debut}seulement steam:1")),
        @('libellé voisin', 'inattendue', @("${debut}aucune")),
        @('un seul mauvais démarrage sur deux', 'inattendue', @("${debut}aucun", "${debut}tous")))) {
      Set-Content "$tmp/journal" $cas[2] -Encoding utf8
      Test-Refus $cas[0] $cas[1] { & $garde -Journal "$tmp/journal" }
    }
    Set-Content "$tmp/journal" "${debut}aucun" -Encoding utf8
    & $garde -Journal "$tmp/journal"

    # 4. Un vrai programme d'essai. Build de développement, jamais publié ; arrêté avant le premier
    # contrôle, qui part au bout de 30 s, et `steam:1` n'existe pas.
    cargo build -p razzia --locked --manifest-path "$PSScriptRoot/../Cargo.toml"
    if ($LASTEXITCODE) { throw "le build d'essai a échoué" }
    Remove-Item Env:RAZZIA_ESSAI
    $env:RAZZIA_DATA_DIR = "$tmp/donnees"
    $app = Start-Process "$PSScriptRoot/../target/debug/razzia.exe" '--hidden' -PassThru
    $log = "$tmp/donnees/journaux/razzia.log"
    for ($i = 0; $i -lt 100 -and -not ((Test-Path $log) -and (Select-String $log -Pattern 'politique=' -Quiet)); $i++) { Start-Sleep -Milliseconds 100 }
    Stop-Process -Id $app.Id
    $app.WaitForExit()
    Test-Refus "vrai programme compilé avec la variable" 'seulement steam:1' { & $garde -Journal $log }
  }
  finally {
    Remove-Item Env:RAZZIA_ESSAI, Env:RAZZIA_DATA_DIR -ErrorAction SilentlyContinue
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
  }
  Write-Output 'Chaque contrôle échoue quand il le doit.'
}
