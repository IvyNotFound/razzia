# Life cycle and budgets of the release build, in a disposable data folder.
# Fails if a target is missed or if the application does not behave as expected.
param(
  [string]$Exe = "$PSScriptRoot/../target/release/razzia.exe",
  [int]$CpuSeconds = 30,
  [string]$Report,
  # CI machine, slow and shared: opening times are shown but not judged.
  [switch]$NoTimings,
  # Opens windows: outside CI, only if the person at the screen agrees.
  [switch]$Consent,
  # Copies here the database and sessions created by the check, for the installer test.
  [string]$Keep
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -and -not $Consent) { throw 'This script opens windows on the screen. Ask first, then run again with -Consent.' }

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
// Cycles per millisecond of computing: the best of ten tries, the others were interrupted.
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
$log = "$data/logs/razzia.log"
$env:RAZZIA_DATA_DIR = $data
$failures = [Collections.Generic.List[string]]::new()
$rows = [Collections.Generic.List[object]]::new()

function Wait-For([string]$What, [int]$Seconds, [scriptblock]$Condition) {
  $t = [Diagnostics.Stopwatch]::StartNew()
  while (-not (& $Condition)) {
    if ($t.Elapsed.TotalSeconds -gt $Seconds) { throw "timed out: $What" }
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
# Tauri's event loop owns a technical window, "visible" and without a title: closing it would kill the application.
function Get-Visible { @([Rz.Win]::Of($app.Id) | Where-Object { [Rz.Win]::IsWindowVisible($_) -and [Rz.Win]::Title($_) -eq 'razzia' }) }
function Get-Ready { @(Select-String -Path $log -Pattern 'window ready ms=(\d+)' -Encoding utf8 -ErrorAction SilentlyContinue | ForEach-Object { [int]$_.Matches[0].Groups[1].Value }) }
function Add-Measure([string]$Name, $Value, $Target, [string]$Unit) {
  $ok = $null -eq $Target -or $Value -le $Target
  if (-not $ok) { $failures.Add("${Name}: $Value $Unit, target $Target") }
  $rows.Add([pscustomobject]@{ Measure = $Name; Value = "$Value $Unit"; Target = $(if ($null -eq $Target) { '-' } else { "<= $Target $Unit" }); Met = $ok })
}
function Get-Phases {
  @(Select-String -Path $log -Pattern '^(\S+) .*state phase=(\w+)' -Encoding utf8 -ErrorAction SilentlyContinue |
    ForEach-Object { [pscustomobject]@{ At = [datetime]$_.Matches[0].Groups[1].Value; Phase = $_.Matches[0].Groups[2].Value } })
}
# Private memory of the application and its WebView2, without counting shared pages twice.
function Get-Tree {
  $all = Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'" -Property ProcessId, ParentProcessId
  $ids = @($app.Id)
  for ($i = 0; $i -lt $ids.Count; $i++) { $ids += @($all | Where-Object ParentProcessId -EQ $ids[$i] | ForEach-Object ProcessId) }
  $perf = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Property IDProcess, WorkingSetPrivate | Where-Object { $ids -contains $_.IDProcess }
  [pscustomobject]@{ WebView2 = $ids.Count - 1; MB = [math]::Round(($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB) }
}
# CPU time of the application, in ms. Counted in cycles: the usual counter moves in steps of 15.6 ms, half
# the target.
function Get-Cpu { [Rz.Win]::Cycles($app.Handle) / $rate }
function Add-Memory([string]$When, $Target) {
  $app.Refresh()
  $private = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $($app.Id)").WorkingSetPrivate
  Add-Measure "Memory $When, working set" ([math]::Round($app.WorkingSet64 / 1MB, 1)) $Target 'MB'
  Add-Measure "Memory $When, private part" ([math]::Round($private / 1MB, 1)) $null 'MB'
}

$rate = [Rz.Win]::Rate()
$app = Start-Process -FilePath $Exe -ArgumentList '--hidden' -PassThru
try {
  $null = Wait-For 'log' 15 { Test-Path $log }
  Start-Sleep -Seconds 4
  & "$PSScriptRoot/guard-trial.ps1" -Log $log
  Add-Measure 'Visible windows at startup' (Get-Visible).Count 0 ''
  Add-Measure 'WebView2 processes at startup' (Get-WebView2) 0 ''
  Add-Memory 'before any opening' 30

  foreach ($try in 1..3) {
    # A second run, like a double click by the user.
    $second = Start-Process -FilePath $Exe -PassThru
    $null = Wait-For 'second instance finished' 10 { $second.HasExited }
    try { $null = Wait-For 'window ready' 20 { (Get-Ready).Count -ge $try } }
    catch { Write-Output "opening ${try}: $((Get-Visible).Count) visible window, $(Get-WebView2) WebView2 processes"; throw }
    if ($try -eq 1) { Add-Measure 'WebView2 processes, window open' (Get-WebView2) $null '' }
    if ((Get-Visible).Count -ne 1) { $failures.Add("opening ${try}: $((Get-Visible).Count) visible window") }
    foreach ($h in Get-Visible) { [Rz.Win]::Send($h, 0x10, 0) } # WM_CLOSE
    if ($try -eq 2) { continue } # reopen at once, while the old window disappears
    $end = Wait-For 'end of WebView2' 30 { (Get-WebView2) -eq 0 }
  }
  $times = Get-Ready
  $max = if ($NoTimings) { $null } else { 500 }
  Add-Measure 'Cold opening' $times[0] $max 'ms'
  Add-Measure 'Later opening' $times[1] $max 'ms'
  Add-Measure 'Immediate reopening' $times[2] $null 'ms'
  Add-Measure 'WebView2 stop after closing' $end $null 's'
  Add-Measure 'Visible windows after closing' (Get-Visible).Count 0 ''

  # The first check starts 30 s after startup and opens hidden store pages. It is the only one of the
  # run. Rest begins when it is over, and must then meet the targets without excuse.
  $null = Wait-For 'start of the first check' 90 { (Get-Phases).Phase -contains 'Checking' }
  $peak = 0; $peakMB = 0; $limit = [Diagnostics.Stopwatch]::StartNew()
  do {
    $tree = Get-Tree
    $peak = [math]::Max($peak, $tree.WebView2); $peakMB = [math]::Max($peakMB, $tree.MB)
    if ($limit.Elapsed.TotalMinutes -gt 7) { throw 'the first check does not finish' }
    Start-Sleep -Milliseconds 300
  } until ((Get-Phases)[-1].Phase -eq 'Idle')
  $phases = Get-Phases
  $start = ($phases | Where-Object Phase -EQ 'Checking')[0].At
  Add-Measure 'Check duration' ([math]::Round(($phases[-1].At - $start).TotalSeconds, 1)) $null 's'
  Add-Measure 'Peak during the check, WebView2' $peak $null ''
  Add-Measure 'Peak during the check, total private memory' $peakMB $null 'MB'
  # A process that stays is a defect of the engine, not of the measure: it then fails here.
  Add-Measure 'WebView2 stop after the check' (Wait-For 'end of WebView2 after the check' 30 { (Get-WebView2) -eq 0 }) $null 's'

  # After a check, the engine still reads a few game pages, one every five seconds. Rest begins when
  # nothing moves for twelve seconds. A more frequent regular wake-up would prevent that calm, so it
  # would fail here.
  $after = [Diagnostics.Stopwatch]::StartNew(); $calm = 0; $startCpu = Get-Cpu; $before = $startCpu
  while ($calm -lt 12) {
    if ($after.Elapsed.TotalMinutes -gt 5) { throw 'the application never rests' }
    Start-Sleep -Seconds 1
    $cpu = Get-Cpu
    $calm = if ($cpu - $before -gt 0.5) { 0 } else { $calm + 1 }
    $before = $cpu
  }
  Add-Measure 'End of the work after the check' ([math]::Round($after.Elapsed.TotalSeconds - 12)) $null 's'
  Add-Measure 'CPU of this work' ([math]::Round($before - $startCpu, 1)) $null 'ms'

  $startCpu = Get-Cpu; $before = $startCpu; $wakes = 0
  for ($i = 0; $i -lt $CpuSeconds; $i++) {
    Start-Sleep -Seconds 1
    $cpu = Get-Cpu
    if ($cpu -gt $before) { $wakes++ }
    $before = $cpu
  }
  Add-Measure "CPU at rest over $CpuSeconds s" ([math]::Round($before - $startCpu, 2)) $CpuSeconds 'ms'
  Add-Measure 'Seconds with some work' $wakes $null "out of $CpuSeconds"
  Add-Measure 'WebView2 processes at rest' (Get-WebView2) 0 ''
  Add-Memory 'at rest, window closed' 30

  $checks = @(Get-Phases | Where-Object Phase -EQ 'Checking').Count
  Add-Measure 'Checks during the measure' $checks 1 ''

  # Simulated end of the Windows session: same messages, sent to this application only.
  $windows = [Rz.Win]::Of($app.Id)
  foreach ($h in $windows) { [Rz.Win]::Send($h, 0x11, 0) } # WM_QUERYENDSESSION
  foreach ($h in $windows) { [Rz.Win]::Send($h, 0x16, 1) } # WM_ENDSESSION
  $null = Wait-For 'stop at the end of the session' 8 { $app.HasExited }
  if (-not (Select-String -Path $log -Pattern 'stopped clean=true' -Encoding utf8 -Quiet)) { $failures.Add('core not told about the end of the session') }

  # The shipped program adds games by itself: prove that it had no chance to do so here.
  & "$PSScriptRoot/guard-trial.ps1" -Database "$data/razzia.db"
  if (Select-String -Path $log -Pattern 'window frame' -Encoding utf8 -Quiet) { $failures.Add('window frame refused by Windows') }

  if ($Keep) {
    $null = New-Item $Keep -ItemType Directory -Force
    Copy-Item "$data/razzia.db*", "$data/sessions" $Keep -Recurse -ErrorAction SilentlyContinue
  }

  $setup = Get-ChildItem "$(Split-Path $Exe)/bundle/nsis/*-setup.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($setup) { Add-Measure 'Installer' ([math]::Round($setup.Length / 1MB, 2)) 15 'MB' }
  Add-Measure 'Program' ([math]::Round((Get-Item $Exe).Length / 1MB, 2)) $null 'MB'
}
finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id }
  Remove-Item Env:RAZZIA_DATA_DIR
  if ((Test-Path $log)) { Get-Content $log -Encoding utf8 | Select-Object -Last 20 }
  Start-Sleep -Milliseconds 500
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
$table = $rows | Format-Table -AutoSize | Out-String -Width 160
$table
if ($Report) { Set-Content -Path $Report -Value $table -Encoding utf8 }
if ($failures.Count) { $failures | ForEach-Object { Write-Output "FAILED: $_" }; exit 1 }
