# Cycle de vie et budgets du build release, dans un dossier de données jetable.
# Échoue si une cible n'est pas tenue ou si l'application ne se comporte pas comme prévu.
param(
  [string]$Exe = "$PSScriptRoot/../target/release/razzia.exe",
  [int]$SecondesCpu = 30,
  [string]$Rapport,
  # Machine de CI, lente et partagée : les durées d'ouverture sont affichées sans être jugées.
  [switch]$SansDurees,
  # Ouvre des fenêtres : hors CI, seulement si la personne devant l'écran est d'accord.
  [switch]$Accord,
  # Copie ici la base et les sessions créées par le contrôle, pour l'essai de l'installateur.
  [string]$Garder
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -and -not $Accord) { throw "Ce script ouvre des fenêtres à l'écran. Demander d'abord, puis relancer avec -Accord." }

Add-Type -Namespace Rz -Name Win -MemberDefinition @'
public delegate bool Visit(IntPtr hwnd, IntPtr state);
[DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr state);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, System.Text.StringBuilder text, int max);
public static string Title(IntPtr hwnd) { var text = new System.Text.StringBuilder(64); GetWindowText(hwnd, text, 64); return text.ToString(); }
[DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr hwnd, uint msg, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
public static System.Collections.Generic.List<IntPtr> Of(int process) {
  var found = new System.Collections.Generic.List<IntPtr>();
  EnumWindows((h, s) => { uint pid; GetWindowThreadProcessId(h, out pid); if (pid == process) found.Add(h); return true; }, IntPtr.Zero);
  return found;
}
[DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);
[DllImport("kernel32.dll")] static extern bool QueryThreadCycleTime(IntPtr thread, out ulong cycles);
[DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
public static ulong Cycles(IntPtr process) { ulong c; if (!QueryProcessCycleTime(process, out c)) throw new System.ComponentModel.Win32Exception(); return c; }
// Cycles par milliseconde de calcul : le meilleur de dix essais, les autres ont été interrompus.
public static double Rate() {
  double best = 0;
  for (int i = 0; i < 10; i++) {
    ulong a, b; var t = System.Diagnostics.Stopwatch.StartNew(); QueryThreadCycleTime(GetCurrentThread(), out a);
    while (t.Elapsed.TotalMilliseconds < 20) { }
    QueryThreadCycleTime(GetCurrentThread(), out b); best = System.Math.Max(best, (b - a) / t.Elapsed.TotalMilliseconds);
  }
  return best;
}
public static void Send(IntPtr hwnd, uint msg, int w) { IntPtr r; SendMessageTimeout(hwnd, msg, (IntPtr)w, IntPtr.Zero, 2, 6000, out r); }
'@

$data = Join-Path ([IO.Path]::GetTempPath()) "razzia-budgets-$PID"
$log = "$data/journaux/razzia.log"
$env:RAZZIA_DATA_DIR = $data
$echecs = [Collections.Generic.List[string]]::new()
$lignes = [Collections.Generic.List[object]]::new()

function Wait-For([string]$Quoi, [int]$Secondes, [scriptblock]$Condition) {
  $t = [Diagnostics.Stopwatch]::StartNew()
  while (-not (& $Condition)) {
    if ($t.Elapsed.TotalSeconds -gt $Secondes) { throw "délai dépassé : $Quoi" }
    Start-Sleep -Milliseconds 100
  }
  [math]::Round($t.Elapsed.TotalSeconds, 1)
}
function Get-WebView2 {
  $all = Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" -Property ProcessId, ParentProcessId
  $ids = @($app.Id)
  for ($i = 0; $i -lt $ids.Count; $i++) { $ids += @($all | Where-Object ParentProcessId -EQ $ids[$i] | ForEach-Object ProcessId) }
  $ids.Count - 1
}
# La boucle de Tauri possède une fenêtre technique « visible » et sans titre : la fermer tuerait l'application.
function Get-Visible { @([Rz.Win]::Of($app.Id) | Where-Object { [Rz.Win]::IsWindowVisible($_) -and [Rz.Win]::Title($_) -eq 'razzia' }) }
function Get-Ready { @(Select-String -Path $log -Pattern 'fenêtre prête ms=(\d+)' -Encoding utf8 -ErrorAction SilentlyContinue | ForEach-Object { [int]$_.Matches[0].Groups[1].Value }) }
function Add-Mesure([string]$Nom, $Valeur, $Cible, [string]$Unite) {
  $ok = $null -eq $Cible -or $Valeur -le $Cible
  if (-not $ok) { $echecs.Add("$Nom : $Valeur $Unite, cible $Cible") }
  $lignes.Add([pscustomobject]@{ Mesure = $Nom; Valeur = "$Valeur $Unite"; Cible = $(if ($null -eq $Cible) { '-' } else { "<= $Cible $Unite" }); Tenu = $ok })
}
function Get-Phases {
  @(Select-String -Path $log -Pattern '^(\S+) .*état phase=(\w+)' -Encoding utf8 -ErrorAction SilentlyContinue |
    ForEach-Object { [pscustomobject]@{ A = [datetime]$_.Matches[0].Groups[1].Value; Phase = $_.Matches[0].Groups[2].Value } })
}
# Mémoire privée de l'application et de ses WebView2, sans compter deux fois les pages partagées.
function Get-Arbre {
  $all = Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" -Property ProcessId, ParentProcessId
  $ids = @($app.Id)
  for ($i = 0; $i -lt $ids.Count; $i++) { $ids += @($all | Where-Object ParentProcessId -EQ $ids[$i] | ForEach-Object ProcessId) }
  $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Property IDProcess, WorkingSetPrivate | Where-Object { $ids -contains $_.IDProcess }
  [pscustomobject]@{ WebView2 = $ids.Count - 1; Mo = [math]::Round(($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB) }
}
# Temps CPU de l'application, en ms. Compté en cycles : le compteur habituel avance par pas de 15,6 ms,
# la moitié de la cible.
function Get-Cpu { [Rz.Win]::Cycles($app.Handle) / $cadence }
function Add-Memoire([string]$Moment, $Cible) {
  $app.Refresh()
  $prive = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($app.Id)").WorkingSetPrivate
  Add-Mesure "Mémoire $Moment, working set" ([math]::Round($app.WorkingSet64 / 1MB, 1)) $Cible 'Mo'
  Add-Mesure "Mémoire $Moment, dont privée" ([math]::Round($prive / 1MB, 1)) $null 'Mo'
}

$cadence = [Rz.Win]::Rate()
$app = Start-Process -FilePath $Exe -ArgumentList '--hidden' -PassThru
try {
  $null = Wait-For 'journal' 15 { Test-Path $log }
  Start-Sleep -Seconds 4
  & "$PSScriptRoot/garde-essai.ps1" -Journal $log
  Add-Mesure 'Fenêtres visibles au démarrage' (Get-Visible).Count 0 ''
  Add-Mesure 'Processus WebView2 au démarrage' (Get-WebView2) 0 ''
  Add-Memoire 'avant toute ouverture' 30

  foreach ($essai in 1..3) {
    # Une seconde exécution, comme un double-clic de l'utilisateur.
    $second = Start-Process -FilePath $Exe -PassThru
    $null = Wait-For 'seconde instance terminée' 10 { $second.HasExited }
    $null = Wait-For 'fenêtre prête' 20 { (Get-Ready).Count -ge $essai }
    if ($essai -eq 1) { Add-Mesure 'Processus WebView2, fenêtre ouverte' (Get-WebView2) $null '' }
    if ((Get-Visible).Count -ne 1) { $echecs.Add("ouverture $essai : $((Get-Visible).Count) fenêtre visible") }
    foreach ($h in Get-Visible) { [Rz.Win]::Send($h, 0x10, 0) } # WM_CLOSE
    if ($essai -eq 2) { continue } # rouvrir aussitôt, pendant que l'ancienne fenêtre disparaît
    $fin = Wait-For 'fin de WebView2' 30 { (Get-WebView2) -eq 0 }
  }
  $temps = Get-Ready
  $max = if ($SansDurees) { $null } else { 500 }
  Add-Mesure 'Ouverture à froid' $temps[0] $max 'ms'
  Add-Mesure 'Ouverture ensuite' $temps[1] $max 'ms'
  Add-Mesure 'Réouverture immédiate' $temps[2] $null 'ms'
  Add-Mesure 'Arrêt de WebView2 après fermeture' $fin $null 's'
  Add-Mesure 'Fenêtres visibles après fermeture' (Get-Visible).Count 0 ''

  # Le premier contrôle part 30 s après le démarrage et ouvre des pages de boutique cachées. C'est le
  # seul de l'exécution. Le repos commence quand il est fini, et tient alors les cibles sans excuse.
  $null = Wait-For 'début du premier contrôle' 90 { (Get-Phases).Phase -contains 'Checking' }
  $pic = 0; $picMo = 0; $limite = [Diagnostics.Stopwatch]::StartNew()
  do {
    $arbre = Get-Arbre
    $pic = [math]::Max($pic, $arbre.WebView2); $picMo = [math]::Max($picMo, $arbre.Mo)
    if ($limite.Elapsed.TotalMinutes -gt 7) { throw 'le premier contrôle ne se termine pas' }
    Start-Sleep -Milliseconds 300
  } until ((Get-Phases)[-1].Phase -eq 'Idle')
  $phases = Get-Phases
  $debut = ($phases | Where-Object Phase -EQ 'Checking')[0].A
  Add-Mesure 'Durée du contrôle' ([math]::Round(($phases[-1].A - $debut).TotalSeconds, 1)) $null 's'
  Add-Mesure 'Pic pendant le contrôle, WebView2' $pic $null ''
  Add-Mesure 'Pic pendant le contrôle, mémoire privée totale' $picMo $null 'Mo'
  # Un processus qui resterait est un défaut du moteur, pas de la mesure : elle échoue alors ici.
  Add-Mesure 'Arrêt de WebView2 après le contrôle' (Wait-For 'fin de WebView2 après le contrôle' 30 { (Get-WebView2) -eq 0 }) $null 's'

  # Après un contrôle, le moteur lit encore quelques fiches de jeu, une toutes les cinq secondes. Le
  # repos commence quand plus rien ne bouge pendant douze secondes. Un réveil régulier plus fréquent
  # empêcherait ce calme, donc échouerait ici.
  $suite = [Diagnostics.Stopwatch]::StartNew(); $calme = 0; $debutCpu = Get-Cpu; $avant = $debutCpu
  while ($calme -lt 12) {
    if ($suite.Elapsed.TotalMinutes -gt 5) { throw "l'application ne se repose jamais" }
    Start-Sleep -Seconds 1
    $cpu = Get-Cpu
    $calme = if ($cpu - $avant -gt 0.5) { 0 } else { $calme + 1 }
    $avant = $cpu
  }
  Add-Mesure 'Fin du travail après le contrôle' ([math]::Round($suite.Elapsed.TotalSeconds - 12)) $null 's'
  Add-Mesure 'CPU de ce travail' ([math]::Round($avant - $debutCpu, 1)) $null 'ms'

  $debutCpu = Get-Cpu; $avant = $debutCpu; $reveils = 0
  for ($i = 0; $i -lt $SecondesCpu; $i++) {
    Start-Sleep -Seconds 1
    $cpu = Get-Cpu
    if ($cpu -gt $avant) { $reveils++ }
    $avant = $cpu
  }
  Add-Mesure "CPU au repos sur $SecondesCpu s" ([math]::Round($avant - $debutCpu, 2)) $SecondesCpu 'ms'
  Add-Mesure 'Secondes où il a travaillé' $reveils $null "sur $SecondesCpu"
  Add-Mesure 'Processus WebView2 au repos' (Get-WebView2) 0 ''
  Add-Memoire 'au repos, fenêtre fermée' 30

  $controles = @(Get-Phases | Where-Object Phase -EQ 'Checking').Count
  Add-Mesure 'Contrôles pendant la mesure' $controles 1 ''

  # Fin de session Windows simulée : mêmes messages, envoyés à cette seule application.
  $fenetres = [Rz.Win]::Of($app.Id)
  foreach ($h in $fenetres) { [Rz.Win]::Send($h, 0x11, 0) } # WM_QUERYENDSESSION
  foreach ($h in $fenetres) { [Rz.Win]::Send($h, 0x16, 1) } # WM_ENDSESSION
  $null = Wait-For 'arrêt en fin de session' 8 { $app.HasExited }
  if (-not (Select-String -Path $log -Pattern 'arrêt clean=true' -Encoding utf8 -Quiet)) { $echecs.Add('core non prévenu en fin de session') }

  # Le programme livré ajoute les jeux lui-même : prouver qu'il n'en a pas eu l'occasion ici.
  & "$PSScriptRoot/garde-essai.ps1" -Base "$data/razzia.db"
  if (Select-String -Path $log -Pattern 'cadre de la fenêtre' -Encoding utf8 -Quiet) { $echecs.Add('cadre de la fenêtre refusé par Windows') }

  if ($Garder) {
    $null = New-Item $Garder -ItemType Directory -Force
    Copy-Item "$data/razzia.db*", "$data/sessions" $Garder -Recurse -ErrorAction SilentlyContinue
  }

  $setup = Get-ChildItem "$(Split-Path $Exe)/bundle/nsis/*-setup.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($setup) { Add-Mesure 'Installateur' ([math]::Round($setup.Length / 1MB, 2)) 15 'Mo' }
  Add-Mesure 'Exécutable' ([math]::Round((Get-Item $Exe).Length / 1MB, 2)) $null 'Mo'
}
finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id }
  Remove-Item Env:RAZZIA_DATA_DIR
  if ((Test-Path $log)) { Get-Content $log -Encoding utf8 | Select-Object -Last 20 }
  Start-Sleep -Milliseconds 500
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
$table = $lignes | Format-Table -AutoSize | Out-String -Width 160
$table
if ($Rapport) { Set-Content -Path $Rapport -Value $table -Encoding utf8 }
if ($echecs.Count) { $echecs | ForEach-Object { Write-Output "ÉCHEC : $_" }; exit 1 }
