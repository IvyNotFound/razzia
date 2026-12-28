# Installe, lance, puis désinstalle pour de vrai, et vérifie qu'il ne reste rien.
# Pour une machine jetable (CI). Ailleurs, il faut l'accord de la personne : -Accord.
param(
  [Parameter(Mandatory)][string]$Installateur,
  # Base et sessions créées par le vrai moteur : `budgets.ps1 -Garder <dossier>`.
  [Parameter(Mandatory)][string]$Donnees,
  [switch]$Accord
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -and -not $Accord) { throw "Ce script installe razzia sur cette machine. Relancer avec -Accord." }

$id = 'io.github.ivynotfound.razzia'
$app = "$env:LOCALAPPDATA\razzia"
$data = "$env:LOCALAPPDATA\$id"
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
if ((Test-Path $app) -or (Test-Path $data)) { throw 'razzia est déjà installé ici : essai refusé.' }

function Assert([string]$Quoi, [bool]$Vrai) {
  if (-not $Vrai) { throw "ÉCHEC : $Quoi" }
  Write-Output "ok : $Quoi"
}
function Wait-For([string]$Quoi, [scriptblock]$Condition) {
  for ($i = 0; $i -lt 150 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 200 }
  Assert $Quoi (& $Condition)
}
function Get-Run { (Get-ItemProperty $run -ErrorAction SilentlyContinue).razzia }
function Get-Raccourcis {
  Get-ChildItem ([Environment]::GetFolderPath('Programs')), ([Environment]::GetFolderPath('Desktop')) -Recurse -Filter '*razzia*' -ErrorAction SilentlyContinue
}
function Install-Razzia {
  $p = Start-Process $Installateur '/S' -PassThru -Wait
  Assert 'installation silencieuse' ($p.ExitCode -eq 0)
}
function Start-Razzia {
  Start-Process "$app\razzia.exe" '--hidden'
  Wait-For 'journal écrit' { Test-Path "$data\journaux\razzia.log" }
  Wait-For 'démarrage avec Windows inscrit' { $null -ne (Get-Run) }
  Assert 'la commande de démarrage vise le programme installé' ((Get-Run) -eq "`"$app\razzia.exe`" --hidden")
  # Seconde exécution : crée le cache de l'interface, que la désinstallation doit retirer.
  Start-Process "$app\razzia.exe"
  Wait-For 'moteur en marche' { Select-String "$data\journaux\razzia.log" -Pattern 'état phase=' -Encoding utf8 -Quiet }
  # Sur le programme réellement livré, pas seulement sur celui qui sort du compilateur.
  & "$PSScriptRoot/garde-essai.ps1" -Journal "$data\journaux\razzia.log"
  Wait-For 'fenêtre ouverte' { Select-String "$data\journaux\razzia.log" -Pattern 'fenêtre prête' -Encoding utf8 -Quiet }
}
# Un autre processus garde un fichier de session ouvert, comme une fenêtre de boutique qui se ferme.
function Lock-Session([int]$Secondes) {
  $fichier = (Get-ChildItem "$data\sessions" -Recurse -File -Filter Cookies -ErrorAction SilentlyContinue | Select-Object -First 1).FullName
  if (-not $fichier) {
    $fichier = "$data\sessions\epic\Cookies"
    $null = New-Item (Split-Path $fichier) -ItemType Directory -Force
    Set-Content $fichier 'essai'
  }
  $code = "`$f = [IO.File]::Open('$fichier', 'Open', 'ReadWrite', 'None'); New-Item '$env:TEMP\razzia-verrou' -Force; Start-Sleep $Secondes; `$f.Close()"
  Remove-Item "$env:TEMP\razzia-verrou" -ErrorAction SilentlyContinue
  $p = Start-Process pwsh -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru -WindowStyle Hidden
  Wait-For "fichier de session verrouillé pour $Secondes s" { Test-Path "$env:TEMP\razzia-verrou" } | Out-Host
  $p
}
function Uninstall-Razzia([string]$Options, [int]$Code = 0) {
  # _?= : le désinstallateur ne se recopie pas ailleurs, donc -Wait attend vraiment la fin.
  $p = Start-Process "$app\uninstall.exe" "/S $Options _?=$app" -PassThru -Wait
  Assert "désinstallation silencieuse, code $Code" ($p.ExitCode -eq $Code)
  Remove-Item "$app\uninstall.exe" -ErrorAction SilentlyContinue # conséquence de _?=
  if ((Test-Path $app) -and -not (Get-ChildItem $app -Force)) { Remove-Item $app }
  Assert 'programme supprimé' (-not (Test-Path $app))
  Assert 'processus arrêté' (-not (Get-Process razzia -ErrorAction SilentlyContinue))
  Assert 'démarrage avec Windows retiré' ($null -eq (Get-Run))
  Assert 'réglage du Gestionnaire des tâches retiré' ($null -eq (Get-ItemProperty $approved -ErrorAction SilentlyContinue).razzia)
  Assert 'raccourcis retirés' (-not (Get-Raccourcis))
  $restes = @(reg.exe query 'HKCU\Software' /s /f razzia 2>$null | Select-String '^HKEY')
  reg.exe query 'HKCU\Software' /s /f razzia 2>$null | Where-Object { $_ -match 'razzia|^HKEY' } | ForEach-Object { Write-Output "  registre : $_" }
  # Traces tenues par l'Explorateur pour tout programme lancé, hors de portée d'un désinstallateur.
  $restes = $restes | Where-Object { $_ -notmatch 'MuiCache|AppCompatFlags|FeatureUsage|UserAssist|\\Shell\\BagMRU' }
  Assert 'aucune clé de registre restante' (-not $restes)
}

# La machine de CI est administratrice : on lit donc le niveau demandé dans le manifeste.
$octets = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($Installateur))
Assert "l'installateur ne demande pas de droits administrateur" ($octets -match 'requestedExecutionLevel level="(asInvoker)"')

Install-Razzia
Assert 'raccourci du menu Démarrer' ([bool](Get-Raccourcis))
Assert 'inscrit dans les applications installées' (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\razzia')
# Sans cette valeur, le désinstallateur demanderait sa langue. Les 32 langues sont vérifiées par `cargo test`.
$langue = (Get-ItemProperty 'HKCU:\Software\IvyNotFound\razzia').'Installer Language'
Assert "l'installateur parle la langue de Windows ($((Get-UICulture).Name), $langue)" ($langue -eq '1033' -and (Get-UICulture).TwoLetterISOLanguageName -eq 'en')
Assert "rien dans le démarrage avant le premier lancement" ($null -eq (Get-Run))

# Données du vrai moteur, tutoriel terminé, boutiques coupées : chaque lancement déclencherait sinon un
# contrôle, et la CI n'a pas à solliciter les boutiques plus d'une fois.
$null = New-Item $data -ItemType Directory -Force
Copy-Item "$Donnees\*" $data -Recurse
$reglages = @'
const { DatabaseSync } = require("node:sqlite");
const value = JSON.stringify({ autostart: true, check_interval_minutes: 360, notify_acquired: true, notify_action: true,
  modes: { epic: "off", gog: "off", steam: "off" }, onboarding_done: true });
new DatabaseSync(process.argv[1]).prepare("INSERT OR REPLACE INTO setting (key, value) VALUES ('settings', ?)").run(value);
'@
node -e $reglages "$data\razzia.db"
if ($LASTEXITCODE) { throw 'réglages non écrits' }
$sessions = @(Get-ChildItem "$data\sessions" -Recurse -File -ErrorAction SilentlyContinue)
Write-Output "sessions créées par le moteur : $($sessions.Count) fichiers, $(@($sessions | Where-Object Name -EQ 'Cookies').Count) fichiers de cookies"
if (-not $sessions) { # aucune offre du jour n'a demandé de page de boutique
  $null = New-Item "$data\sessions\epic" -ItemType Directory -Force
  Set-Content "$data\sessions\epic\essai" 'essai'
}
Start-Razzia
# Désactivé dans le Gestionnaire des tâches : la valeur doit partir aussi.
if (-not (Test-Path $approved)) { $null = New-Item $approved -Force }
Set-ItemProperty $approved razzia ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Type Binary
Write-Output '--- désinstallation en gardant les données'
Uninstall-Razzia ''
$gardes = Get-ChildItem $data -Name | Sort-Object
Assert "seules la base et les sessions restent ($($gardes -join ', '))" (($gardes -contains 'razzia.db') -and -not ($gardes -notmatch '^(razzia\.db(-wal|-shm)?|sessions)$'))
Assert 'sessions intactes' ((Get-ChildItem "$data\sessions" -Recurse -File).Count -gt 0)

Write-Output '--- effacement, avec un fichier de session verrouillé cinq secondes'
Install-Razzia
Start-Razzia
$null = Lock-Session 5
Uninstall-Razzia '/DELETEAPPDATA'
Assert 'données effacées, sessions comprises' (-not (Test-Path $data))

Write-Output '--- effacement impossible : il doit être signalé'
Install-Razzia
$verrou = Lock-Session 60
Uninstall-Razzia '/DELETEAPPDATA' 3
Assert 'le fichier verrouillé est encore là' (Test-Path "$data\sessions\epic\Cookies")
Stop-Process -Id $verrou.Id
$verrou.WaitForExit()
Remove-Item $data -Recurse -Force
Write-Output 'Tout est propre.'
