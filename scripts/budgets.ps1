# Cycle de vie et budgets du build release, dans un dossier de données jetable.
# Échoue si une cible n'est pas tenue ou si l'application ne se comporte pas comme prévu.
param(
  [string]$Exe = "$PSScriptRoot/../target/release/razzia.exe",
  [int]$SecondesCpu = 30,
  [string]$Rapport,
  # Machine de CI, lente et partagée : les durées d'ouverture sont affichées sans être jugées.
  [switch]$SansDurees,
  # Ouvre des fenêtres : hors CI, seulement si la personne devant l'écran est d'accord.
  [switch]$Accord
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
function Add-Memoire([string]$Moment, $Cible) {
  $app.Refresh()
  $prive = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($app.Id)").WorkingSetPrivate
  Add-Mesure "Mémoire $Moment, working set" ([math]::Round($app.WorkingSet64 / 1MB, 1)) $Cible 'Mo'
  Add-Mesure "Mémoire $Moment, dont privée" ([math]::Round($prive / 1MB, 1)) $null 'Mo'
}

$app = Start-Process -FilePath $Exe -ArgumentList '--hidden' -PassThru
try {
  $null = Wait-For 'journal' 15 { Test-Path $log }
  Start-Sleep -Seconds 4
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

  Start-Sleep -Seconds 8
  $app.Refresh(); $cpu = $app.TotalProcessorTime.TotalMilliseconds
  Start-Sleep -Seconds $SecondesCpu
  $app.Refresh(); $cpu = $app.TotalProcessorTime.TotalMilliseconds - $cpu
  Add-Mesure "CPU au repos sur $SecondesCpu s" ([math]::Round($cpu)) ([math]::Round($SecondesCpu)) 'ms'
  Add-Mesure 'Processus WebView2 au repos' (Get-WebView2) 0 ''
  Add-Memoire 'au repos, fenêtre fermée' 30

  # Fin de session Windows simulée : mêmes messages, envoyés à cette seule application.
  $fenetres = [Rz.Win]::Of($app.Id)
  foreach ($h in $fenetres) { [Rz.Win]::Send($h, 0x11, 0) } # WM_QUERYENDSESSION
  foreach ($h in $fenetres) { [Rz.Win]::Send($h, 0x16, 1) } # WM_ENDSESSION
  $null = Wait-For 'arrêt en fin de session' 8 { $app.HasExited }
  if (-not (Select-String -Path $log -Pattern 'arrêt clean=true' -Encoding utf8 -Quiet)) { $echecs.Add('core non prévenu en fin de session') }

  $setup = Get-ChildItem "$(Split-Path $Exe)/bundle/nsis/*-setup.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($setup) { Add-Mesure 'Installateur' ([math]::Round($setup.Length / 1MB, 2)) 15 'Mo' }
  Add-Mesure 'Exécutable' ([math]::Round((Get-Item $Exe).Length / 1MB, 2)) $null 'Mo'
}
finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id }
  Remove-Item Env:RAZZIA_DATA_DIR
  if ($echecs.Count -and (Test-Path $log)) { Get-Content $log -Encoding utf8 | Select-Object -Last 20 }
  Start-Sleep -Milliseconds 500
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
$table = $lignes | Format-Table -AutoSize | Out-String -Width 160
$table
if ($Rapport) { Set-Content -Path $Rapport -Value $table -Encoding utf8 }
if ($echecs.Count) { $echecs | ForEach-Object { Write-Output "ÉCHEC : $_" }; exit 1 }
