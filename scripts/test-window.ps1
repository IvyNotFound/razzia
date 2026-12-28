# The window draws its own title bar: checks, with the mouse and the keyboard, that it behaves like an
# ordinary Windows window. Moves the mouse and opens windows: in CI only.
param(
  [string]$Exe = "$PSScriptRoot/../target/release/razzia.exe",
  # Database created by the real engine: `budgets.ps1 -Keep <folder>`.
  [Parameter(Mandatory)][string]$DataFolder,
  # Screenshots, to look at.
  [Parameter(Mandatory)][string]$Screenshots
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'Takes over the mouse and the keyboard: in CI only.' }

Add-Type -AssemblyName System.Drawing
Add-Type -Namespace Rz -Name Ui -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; public override string ToString() { return L + "," + T + " " + (R - L) + "x" + (B - T); } }
[StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] public struct Mode {
  [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Device; public short Spec, Driver, Size, Extra; public int Fields, X, Y, Orientation, Output;
  public short Color, Duplex, YRes, TT, Collate; [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string Form;
  public short LogPixels; public int Bits, Width, Height, Flags, Frequency, A, B, C, D, E, F, G, H; }
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettings(string device, int mode, ref Mode m);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettings(ref Mode m, int flags);
public static int Resize(int w, int h) { var m = new Mode(); m.Size = (short)Marshal.SizeOf(m); EnumDisplaySettings(null, -1, ref m); m.Width = w; m.Height = h; m.Fields = 0x180000; return ChangeDisplaySettings(ref m, 0); }
delegate bool Visit(IntPtr hwnd, IntPtr state);
[DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr state);
[DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, System.Text.StringBuilder text, int max);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder text, int max);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
static IntPtr Find(int process, string title, string name) {
  IntPtr found = IntPtr.Zero;
  EnumWindows((h, s) => { uint pid; GetWindowThreadProcessId(h, out pid); if (pid != process || !IsWindowVisible(h)) return true;
    var text = new System.Text.StringBuilder(64); if (title != null) GetWindowText(h, text, 64); else GetClassName(h, text, 64);
    if (text.ToString() == (title ?? name)) found = h; return true; }, IntPtr.Zero);
  return found;
}
public static IntPtr Main(int process) { return Find(process, "Razzia", null); }
public static IntPtr Popup(int process) { return Find(process, null, "#32768"); }
[DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hwnd);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int cmd);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
[DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out Rect r);
[DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr hwnd, ref Point p);
[DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action, uint a, out Rect r, uint b);
[DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int what, out Rect r, int size);
public static Rect Client(IntPtr h) { Rect r; GetClientRect(h, out r); var p = new Point(); ClientToScreen(h, ref p); r.L += p.X; r.R += p.X; r.T += p.Y; r.B += p.Y; return r; }
public static Rect Frame(IntPtr h) { Rect r; DwmGetWindowAttribute(h, 9, out r, 16); return r; }
public static Rect Work() { Rect r; SystemParametersInfo(0x30, 0, out r, 0); return r; }
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, IntPtr extra);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
'@
$U = [Rz.Ui]
$zero = [IntPtr]::Zero
$null = New-Item $Screenshots -ItemType Directory -Force

function Assert([string]$What, [bool]$Condition) {
  if (-not $Condition) { Save-Screen 'failure'; throw "FAILED: $What (window $($U::Frame($script:h)))" }
  Write-Output "ok: $What"
}
function Wait-For([string]$What, [scriptblock]$Condition) {
  for ($i = 0; $i -lt 50 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 100 }
  Assert $What ([bool](& $Condition))
}
function Save-Screen([string]$Name) {
  $z = [Rz.Ui+Rect]$U::Frame($script:h)
  if ($Name -eq 'failure' -or $z.R -le $z.L) { $w = 1920; $hh = 1080; $x = 0; $y = 0 } else { $x = [math]::Max(0, $z.L - 20); $y = [math]::Max(0, $z.T - 20); $w = $z.R - $z.L + 40; $hh = $z.B - $z.T + 40 }
  $image = [Drawing.Bitmap]::new($w, $hh)
  $g = [Drawing.Graphics]::FromImage($image)
  $g.CopyFromScreen($x, $y, 0, 0, $image.Size)
  $image.Save("$Screenshots/$Name.png"); $g.Dispose(); $image.Dispose()
}
function Get-Pixel([int]$X, [int]$Y) {
  $image = [Drawing.Bitmap]::new(1, 1); $g = [Drawing.Graphics]::FromImage($image)
  $g.CopyFromScreen($X, $Y, 0, 0, $image.Size)
  $c = $image.GetPixel(0, 0); $g.Dispose(); $image.Dispose()
  '#{0:x2}{1:x2}{2:x2}' -f $c.R, $c.G, $c.B
}
function Move-Mouse([int]$X, [int]$Y) { $null = $U::SetCursorPos($X, $Y); $U::mouse_event(1, 0, 0, 0, $zero); Start-Sleep -Milliseconds 120 }
function Send-Click([int]$X, [int]$Y, [int]$Times = 1, [switch]$Right) {
  Move-Mouse $X $Y
  $down, $up = if ($Right) { 8, 16 } else { 2, 4 }
  for ($i = 0; $i -lt $Times; $i++) { $U::mouse_event($down, 0, 0, 0, $zero); Start-Sleep -Milliseconds 40; $U::mouse_event($up, 0, 0, 0, $zero); Start-Sleep -Milliseconds 60 }
  Start-Sleep -Milliseconds 500
}
function Move-Drag([int]$X, [int]$Y, [int]$ToX, [int]$ToY) {
  Move-Mouse $X $Y
  $U::mouse_event(2, 0, 0, 0, $zero); Start-Sleep -Milliseconds 200
  foreach ($i in 1..12) { $null = $U::SetCursorPos($X + ($ToX - $X) * $i / 12, $Y + ($ToY - $Y) * $i / 12); $U::mouse_event(1, 0, 0, 0, $zero); Start-Sleep -Milliseconds 30 }
  Start-Sleep -Milliseconds 300
  $U::mouse_event(4, 0, 0, 0, $zero); Start-Sleep -Milliseconds 700
}
function Send-Keys([byte[]]$Keys) {
  foreach ($t in $Keys) { $U::keybd_event($t, 0, $(if ($t -in 0x5B, 0x25, 0x26, 0x27, 0x28) { 1 } else { 0 }), $zero); Start-Sleep -Milliseconds 40 }
  [array]::Reverse($Keys)
  foreach ($t in $Keys) { $U::keybd_event($t, 0, $(if ($t -in 0x5B, 0x25, 0x26, 0x27, 0x28) { 3 } else { 2 }), $zero); Start-Sleep -Milliseconds 40 }
  Start-Sleep -Milliseconds 700
}
function Reset-Window { $null = $U::ShowWindow($h, 9); $null = $U::SetWindowPos($h, $zero, 300, 150, 1080, 720, 0x14); Start-Sleep -Milliseconds 500 }
function Get-Points {
  $script:c = $U::Client($h)
  $script:bar = @((($c.L + $c.R) / 2), ($c.T + 17))
  $script:buttons = @{ minimize = $c.R - 115; maximize = $c.R - 69; close = $c.R - 23 }
}
function Open-Window([int]$Count) {
  if ($Count -gt 1) { Start-Process $Exe -Wait }
  Wait-For "window $Count opened" { @(Select-String $log -Pattern 'window ready' -Encoding utf8 -ErrorAction SilentlyContinue).Count -ge $Count }
  $script:h = $U::Main($app.Id)
  $null = $U::SetForegroundWindow($h)
  Start-Sleep -Milliseconds 1500
  Reset-Window
  Get-Points
}

Write-Output "screen 1920x1080: $($U::Resize(1920, 1080))"
$data = Join-Path ([IO.Path]::GetTempPath()) "razzia-window-$PID"
Copy-Item $DataFolder $data -Recurse
# No check: CI has no reason to call the stores more than once.
node --no-warnings "$PSScriptRoot/disable-stores.cjs" "$data/razzia.db"
if ($LASTEXITCODE) { throw 'settings not written' }
$log = "$data/logs/razzia.log"
$env:RAZZIA_DATA_DIR = $data
$h = $zero
$app = Start-Process $Exe -PassThru
try {
  Open-Window 1
  Assert 'the page starts at the top of the window: no Windows bar' ($c.T - $U::Frame($h).T -le 1)
  Assert 'the window is in the foreground' ($U::GetForegroundWindow() -eq $h)
  $green = Get-Pixel $bar[0] ($c.T + 25)
  Assert "green bar ($green)" ($green -eq '#1f4d3e')
  Save-Screen 'normal'
  foreach ($name in 'minimize', 'maximize', 'close') {
    Move-Mouse $buttons[$name] ($c.T + 25)
    Start-Sleep -Milliseconds 300
    $hover = Get-Pixel ($buttons[$name] - 14) ($c.T + 25)
    Assert "hover on `"$name`" ($hover)" ($hover -eq '#33755f')
    Save-Screen "hover-$name"
  }

  $work = $U::Work()
  Send-Click $buttons.maximize ($c.T + 17)
  Assert 'the button maximizes' $U::IsZoomed($h)
  Assert "maximized, it fills the screen without the taskbar ($($U::Client($h)); $work)" ("$($U::Client($h))" -eq "$work" -and $work.B -lt 1080)
  Get-Points; Save-Screen 'maximized'
  Send-Click $buttons.maximize ($c.T + 17)
  Assert 'the button restores' (-not $U::IsZoomed($h))
  Get-Points
  Send-Click $bar[0] $bar[1] 2
  Assert 'a double click on the bar maximizes' $U::IsZoomed($h)
  Get-Points
  Send-Click $bar[0] $bar[1] 2
  Assert 'a double click restores' (-not $U::IsZoomed($h))

  Reset-Window; Get-Points; $a = $U::Frame($h)
  Move-Drag $bar[0] $bar[1] ($bar[0] + 90) ($bar[1] + 60)
  $b = $U::Frame($h)
  Assert "the bar moves the window ($a then $b)" ([math]::Abs($b.L - $a.L - 90) -le 12 -and [math]::Abs($b.T - $a.T - 60) -le 12 -and ($b.R - $b.L) -eq ($a.R - $a.L))
  foreach ($edge in @(
      @('left', 'L', { $f.L - 3 }, { ($f.T + $f.B) / 2 }, -60, 0), @('right', 'R', { $f.R + 2 }, { ($f.T + $f.B) / 2 }, 60, 0),
      @('top', 'T', { ($f.L + $f.R) / 2 }, { $f.T + 2 }, 0, -40), @('bottom', 'B', { ($f.L + $f.R) / 2 }, { $f.B + 2 }, 0, 40),
      @('bottom right corner', 'B', { $f.R + 2 }, { $f.B + 2 }, 40, 40))) {
    Reset-Window; $f = $U::Frame($h)
    $x = [int](& $edge[2]); $y = [int](& $edge[3])
    Move-Drag $x $y ($x + $edge[4]) ($y + $edge[5])
    $g = $U::Frame($h)
    Assert "the $($edge[0]) edge resizes ($f then $g)" ([math]::Abs($g.($edge[1]) - $f.($edge[1])) -ge 30)
  }

  Reset-Window; Get-Points
  Move-Drag $bar[0] $bar[1] $bar[0] 0
  Assert "dragged to the top of the screen, it maximizes" $U::IsZoomed($h)
  Reset-Window; Get-Points
  Move-Drag $bar[0] $bar[1] 0 500
  Send-Keys 0x1B
  $f = $U::Frame($h)
  Assert "dragged to the left, it snaps ($f)" ($f.L -le 0 -and [math]::Abs($f.R - $work.R / 2) -le 60 -and [math]::Abs($f.B - $work.B) -le 2)
  Reset-Window; $null = $U::SetForegroundWindow($h)
  Send-Keys 0x5B, 0x26
  Assert 'Win+Up maximizes' $U::IsZoomed($h)
  Send-Keys 0x5B, 0x28
  Assert 'Win+Down restores' (-not $U::IsZoomed($h))
  Send-Keys 0x5B, 0x27
  Send-Keys 0x1B
  $f = $U::Frame($h)
  Assert "Win+Right snaps ($f)" ([math]::Abs($f.R - $work.R) -le 2 -and [math]::Abs($f.L - $work.R / 2) -le 60)

  Reset-Window; $null = $U::SetForegroundWindow($h); Get-Points
  Send-Click $bar[0] $bar[1] -Right
  Assert 'a right click on the bar opens the system menu' ($U::Popup($app.Id) -ne $zero)
  Save-Screen 'system-menu'
  Send-Keys 0x1B
  Wait-For 'the menu closes' { $U::Popup($app.Id) -eq $zero }
  Send-Click $bar[0] $bar[1]
  Send-Keys 0x12, 0x20
  Assert 'Alt+Space opens the system menu' ($U::Popup($app.Id) -ne $zero)
  Send-Keys 0x1B
  Send-Keys 0x1B

  Send-Click $buttons.minimize ($c.T + 17)
  Assert 'the button minimizes' $U::IsIconic($h)
  Reset-Window; $null = $U::SetForegroundWindow($h); Get-Points
  Send-Click $buttons.close ($c.T + 17)
  Wait-For '"Close" destroys the window' { $U::Main($app.Id) -eq $zero }
  Assert 'the application keeps running' (-not $app.HasExited)
  Open-Window 2
  Send-Click $bar[0] $bar[1]
  Send-Keys 0x12, 0x73
  Wait-For 'Alt+F4 destroys the window' { $U::Main($app.Id) -eq $zero }
  Assert 'the application keeps running' (-not $app.HasExited)
  if (Select-String $log -Pattern 'window frame|system menu' -Encoding utf8 -Quiet) { throw 'FAILED: Windows or WebView2 refused a window setting' }
  Write-Output 'The window behaves like a Windows window.'
}
finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id }
  Remove-Item Env:RAZZIA_DATA_DIR
  if (Test-Path $log) { Get-Content $log -Encoding utf8 | Select-Object -Last 15 }
  Start-Sleep -Seconds 1
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
