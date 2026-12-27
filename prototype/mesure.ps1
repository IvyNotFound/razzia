# Lance le scénario "idle" et mesure l'arbre de processus à chaque étape.
param([string]$Exe = "$PSScriptRoot\target\release\razzia-proto.exe", [string]$Out)
$ErrorActionPreference = 'Stop'
$p = Start-Process -FilePath $Exe -ArgumentList 'idle' -PassThru -NoNewWindow -RedirectStandardOutput "$Out.stages"
$rows = @(); $seen = @{}; $cpu0 = $null
function Get-Tree([int]$root) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name
  $ids = @($root); $i = 0
  while ($i -lt $ids.Count) { $cur = $ids[$i]; $ids += @($all | Where-Object { $_.ParentProcessId -eq $cur -and $_.Name -eq 'msedgewebview2.exe' } | ForEach-Object { $_.ProcessId }); $i++ }
  $ids
}
$delay = @{ '1_demarrage_sans_webview' = 10; '2_trois_boutiques_ouvertes' = 12; '3_boutiques_detruites' = 35; '4_fenetre_detruite' = 10 }
while (-not $p.HasExited) {
  Start-Sleep -Milliseconds 500
  $names = @(Get-Content "$Out.stages" -ErrorAction SilentlyContinue | ForEach-Object { try { $_ | ConvertFrom-Json } catch {} } | Where-Object { $_.kind -eq 'etape' } | ForEach-Object { $_.data })
  foreach ($n in $names) {
    if ($seen[$n] -or -not $delay.ContainsKey($n)) { continue }
    $seen[$n] = $true; Start-Sleep -Seconds $delay[$n]
    $ids = Get-Tree $p.Id
    $perf = @(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess })
    $row = [ordered]@{ etape = $n; webview2 = $ids.Count - 1
      app_prive_Mo = [math]::Round(($perf | Where-Object IDProcess -eq $p.Id).WorkingSetPrivate / 1MB, 1)
      app_ws_Mo = [math]::Round((Get-Process -Id $p.Id).WorkingSet64 / 1MB, 1)
      total_prive_Mo = [math]::Round(($perf | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 1) }
    if ($n -eq '4_fenetre_detruite') { $p.Refresh(); $c0 = $p.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds 60; $p.Refresh(); $row.cpu_ms_sur_60s = [math]::Round($p.TotalProcessorTime.TotalMilliseconds - $c0, 1) }
    $rows += [pscustomobject]$row
  }
}
$rows | ConvertTo-Json | Set-Content "$Out.json"
$rows | Format-List
Get-Content "$Out.stages" | Select-String 'ouverture_ui_ms|navigation_bloquee|popup'
