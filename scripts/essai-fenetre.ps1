# La fenêtre dessine sa barre de titre : vérifie, à la souris et au clavier, qu'elle se comporte comme
# une fenêtre Windows ordinaire. Bouge la souris et ouvre des fenêtres : en CI seulement.
param(
  [string]$Exe = "$PSScriptRoot/../target/release/razzia.exe",
  # Base créée par le vrai moteur : `budgets.ps1 -Garder <dossier>`.
  [Parameter(Mandatory)][string]$Donnees,
  # Captures d'écran, à regarder.
  [Parameter(Mandatory)][string]$Captures
)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'Prend la souris et le clavier : en CI seulement.' }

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
public static IntPtr Main(int process) { return Find(process, "razzia", null); }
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
[DllImport("user32.dll")] public static extern bool LockWorkStation();
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, int data, IntPtr extra);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
'@
$U = [Rz.Ui]
$zero = [IntPtr]::Zero
$null = New-Item $Captures -ItemType Directory -Force

function Assert([string]$Quoi, [bool]$Vrai) {
  if (-not $Vrai) { Save-Ecran 'echec'; throw "ÉCHEC : $Quoi (fenêtre $($U::Frame($script:h)))" }
  Write-Output "ok : $Quoi"
}
function Wait-For([string]$Quoi, [scriptblock]$Condition) {
  for ($i = 0; $i -lt 50 -and -not (& $Condition); $i++) { Start-Sleep -Milliseconds 100 }
  Assert $Quoi ([bool](& $Condition))
}
function Save-Ecran([string]$Nom) {
  $z = [Rz.Ui+Rect]$U::Frame($script:h)
  if ($Nom -eq 'echec' -or $z.R -le $z.L) { $w = 1920; $hh = 1080; $x = 0; $y = 0 } else { $x = [math]::Max(0, $z.L - 20); $y = [math]::Max(0, $z.T - 20); $w = $z.R - $z.L + 40; $hh = $z.B - $z.T + 40 }
  $image = [Drawing.Bitmap]::new($w, $hh)
  $g = [Drawing.Graphics]::FromImage($image)
  $g.CopyFromScreen($x, $y, 0, 0, $image.Size)
  $image.Save("$Captures/$Nom.png"); $g.Dispose(); $image.Dispose()
}
function Get-Pixel([int]$X, [int]$Y) {
  $image = [Drawing.Bitmap]::new(1, 1); $g = [Drawing.Graphics]::FromImage($image)
  $g.CopyFromScreen($X, $Y, 0, 0, $image.Size)
  $c = $image.GetPixel(0, 0); $g.Dispose(); $image.Dispose()
  '#{0:x2}{1:x2}{2:x2}' -f $c.R, $c.G, $c.B
}
function Move-Souris([int]$X, [int]$Y) { $null = $U::SetCursorPos($X, $Y); $U::mouse_event(1, 0, 0, 0, $zero); Start-Sleep -Milliseconds 120 }
function Send-Clic([int]$X, [int]$Y, [int]$Fois = 1, [switch]$Droit) {
  Move-Souris $X $Y
  $bas, $haut = if ($Droit) { 8, 16 } else { 2, 4 }
  for ($i = 0; $i -lt $Fois; $i++) { $U::mouse_event($bas, 0, 0, 0, $zero); Start-Sleep -Milliseconds 40; $U::mouse_event($haut, 0, 0, 0, $zero); Start-Sleep -Milliseconds 60 }
  Start-Sleep -Milliseconds 500
}
function Move-Glisser([int]$X, [int]$Y, [int]$VersX, [int]$VersY) {
  Move-Souris $X $Y
  $U::mouse_event(2, 0, 0, 0, $zero); Start-Sleep -Milliseconds 200
  foreach ($i in 1..12) { $null = $U::SetCursorPos($X + ($VersX - $X) * $i / 12, $Y + ($VersY - $Y) * $i / 12); $U::mouse_event(1, 0, 0, 0, $zero); Start-Sleep -Milliseconds 30 }
  Start-Sleep -Milliseconds 300
  $U::mouse_event(4, 0, 0, 0, $zero); Start-Sleep -Milliseconds 700
}
function Send-Touches([byte[]]$Touches) {
  foreach ($t in $Touches) { $U::keybd_event($t, 0, $(if ($t -in 0x5B, 0x25, 0x26, 0x27, 0x28) { 1 } else { 0 }), $zero); Start-Sleep -Milliseconds 40 }
  [array]::Reverse($Touches)
  foreach ($t in $Touches) { $U::keybd_event($t, 0, $(if ($t -in 0x5B, 0x25, 0x26, 0x27, 0x28) { 3 } else { 2 }), $zero); Start-Sleep -Milliseconds 40 }
  Start-Sleep -Milliseconds 700
}
function Reset-Fenetre { $null = $U::ShowWindow($h, 9); $null = $U::SetWindowPos($h, $zero, 300, 150, 1080, 720, 0x14); Start-Sleep -Milliseconds 500 }
function Get-Points {
  $script:c = $U::Client($h)
  $script:barre = @((($c.L + $c.R) / 2), ($c.T + 17))
  $script:boutons = @{ reduire = $c.R - 115; agrandir = $c.R - 69; fermer = $c.R - 23 }
}
function Open-Fenetre([int]$Combien) {
  if ($Combien -gt 1) { Start-Process $Exe -Wait }
  Wait-For "fenêtre $Combien ouverte" { @(Select-String $log -Pattern 'fenêtre prête' -Encoding utf8 -ErrorAction SilentlyContinue).Count -ge $Combien }
  $script:h = $U::Main($app.Id)
  $null = $U::SetForegroundWindow($h)
  Start-Sleep -Milliseconds 1500
  Reset-Fenetre
  Get-Points
}

Write-Output "écran 1920x1080 : $($U::Resize(1920, 1080))"
$data = Join-Path ([IO.Path]::GetTempPath()) "razzia-fenetre-$PID"
Copy-Item $Donnees $data -Recurse
# Aucun contrôle : la CI n'a pas à solliciter les boutiques plus d'une fois.
node --no-warnings "$PSScriptRoot/couper-boutiques.cjs" "$data/razzia.db"
if ($LASTEXITCODE) { throw 'réglages non écrits' }
$log = "$data/journaux/razzia.log"
$env:RAZZIA_DATA_DIR = $data
$h = $zero
$app = Start-Process $Exe -PassThru
try {
  Open-Fenetre 1
  Assert 'la page commence en haut de la fenêtre : aucune barre de Windows' ($c.T - $U::Frame($h).T -le 1)
  Assert "la fenêtre est au premier plan" ($U::GetForegroundWindow() -eq $h)
  $vert = Get-Pixel $barre[0] ($c.T + 25)
  Assert "barre verte ($vert)" ($vert -eq '#1f4d3e')
  Save-Ecran 'normale'
  foreach ($nom in 'reduire', 'agrandir', 'fermer') {
    Move-Souris $boutons[$nom] ($c.T + 25)
    Start-Sleep -Milliseconds 300
    $survol = Get-Pixel ($boutons[$nom] - 14) ($c.T + 25)
    Assert "survol de « $nom » ($survol)" ($survol -eq '#33755f')
    Save-Ecran "survol-$nom"
  }

  $work = $U::Work()
  Send-Clic $boutons.agrandir ($c.T + 17)
  Assert 'le bouton agrandit' $U::IsZoomed($h)
  Assert "agrandie, elle remplit l'écran sans la barre des tâches ($($U::Client($h)) ; $work)" ("$($U::Client($h))" -eq "$work" -and $work.B -lt 1080)
  Get-Points; Save-Ecran 'agrandie'
  Send-Clic $boutons.agrandir ($c.T + 17)
  Assert 'le bouton restaure' (-not $U::IsZoomed($h))
  Get-Points
  Send-Clic $barre[0] $barre[1] 2
  Assert 'un double-clic sur la barre agrandit' $U::IsZoomed($h)
  Get-Points
  Send-Clic $barre[0] $barre[1] 2
  Assert 'un double-clic restaure' (-not $U::IsZoomed($h))

  Reset-Fenetre; Get-Points; $a = $U::Frame($h)
  Move-Glisser $barre[0] $barre[1] ($barre[0] + 90) ($barre[1] + 60)
  $b = $U::Frame($h)
  Assert "la barre déplace la fenêtre ($a puis $b)" ([math]::Abs($b.L - $a.L - 90) -le 12 -and [math]::Abs($b.T - $a.T - 60) -le 12 -and ($b.R - $b.L) -eq ($a.R - $a.L))
  foreach ($bord in @(
      @('gauche', 'L', { $f.L - 3 }, { ($f.T + $f.B) / 2 }, -60, 0), @('droit', 'R', { $f.R + 2 }, { ($f.T + $f.B) / 2 }, 60, 0),
      @('haut', 'T', { ($f.L + $f.R) / 2 }, { $f.T + 2 }, 0, -40), @('bas', 'B', { ($f.L + $f.R) / 2 }, { $f.B + 2 }, 0, 40),
      @('bas droit, en coin,', 'B', { $f.R + 2 }, { $f.B + 2 }, 40, 40))) {
    Reset-Fenetre; $f = $U::Frame($h)
    $x = [int](& $bord[2]); $y = [int](& $bord[3])
    Move-Glisser $x $y ($x + $bord[4]) ($y + $bord[5])
    $g = $U::Frame($h)
    Assert "le bord $($bord[0]) redimensionne ($f puis $g)" ([math]::Abs($g.($bord[1]) - $f.($bord[1])) -ge 30)
  }

  Reset-Fenetre; Get-Points
  Move-Glisser $barre[0] $barre[1] $barre[0] 0
  Assert "glissée en haut de l'écran, elle s'agrandit" $U::IsZoomed($h)
  Reset-Fenetre; Get-Points
  Move-Glisser $barre[0] $barre[1] 0 500
  Send-Touches 0x1B
  $f = $U::Frame($h)
  Assert "glissée à gauche, elle s'ancre ($f)" ($f.L -le 0 -and [math]::Abs($f.R - $work.R / 2) -le 60 -and [math]::Abs($f.B - $work.B) -le 2)
  Reset-Fenetre; $null = $U::SetForegroundWindow($h)
  Send-Touches 0x5B, 0x26
  Assert 'Win+Haut agrandit' $U::IsZoomed($h)
  Send-Touches 0x5B, 0x28
  Assert 'Win+Bas restaure' (-not $U::IsZoomed($h))
  Send-Touches 0x5B, 0x27
  Send-Touches 0x1B
  $f = $U::Frame($h)
  Assert "Win+Droite ancre ($f)" ([math]::Abs($f.R - $work.R) -le 2 -and [math]::Abs($f.L - $work.R / 2) -le 60)

  Reset-Fenetre; $null = $U::SetForegroundWindow($h); Get-Points
  Send-Clic $barre[0] $barre[1] -Droit
  Assert 'un clic droit sur la barre ouvre le menu système' ($U::Popup($app.Id) -ne $zero)
  Save-Ecran 'menu-systeme'
  Send-Touches 0x1B
  Wait-For 'le menu se ferme' { $U::Popup($app.Id) -eq $zero }
  Send-Clic $barre[0] $barre[1]
  Send-Touches 0x12, 0x20
  Assert 'Alt+Espace ouvre le menu système' ($U::Popup($app.Id) -ne $zero)
  Send-Touches 0x1B
  Send-Touches 0x1B

  Send-Clic $boutons.reduire ($c.T + 17)
  Assert 'le bouton réduit' $U::IsIconic($h)
  Reset-Fenetre; $null = $U::SetForegroundWindow($h); Get-Points
  Send-Clic $boutons.fermer ($c.T + 17)
  Wait-For '« Fermer » détruit la fenêtre' { $U::Main($app.Id) -eq $zero }
  Assert "l'application continue" (-not $app.HasExited)
  Open-Fenetre 2
  Send-Clic $barre[0] $barre[1]
  Send-Touches 0x12, 0x73
  Wait-For 'Alt+F4 détruit la fenêtre' { $U::Main($app.Id) -eq $zero }
  Assert "l'application continue" (-not $app.HasExited)
  # En dernier : l'écran de la machine reste verrouillé.
  $null = $U::LockWorkStation()
  Wait-For 'le verrouillage de Windows est reçu' { Select-String $log -Pattern 'session verrouillée' -Encoding utf8 -Quiet }
  if (Select-String $log -Pattern 'cadre de la fenêtre|menu système|verrouillage de session' -Encoding utf8 -Quiet) { throw 'ÉCHEC : Windows ou WebView2 a refusé un réglage de la fenêtre' }
  Write-Output 'La fenêtre se comporte comme une fenêtre Windows.'
}
finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id }
  Remove-Item Env:RAZZIA_DATA_DIR
  if (Test-Path $log) { Get-Content $log -Encoding utf8 | Select-Object -Last 15 }
  Start-Sleep -Seconds 1
  Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
}
