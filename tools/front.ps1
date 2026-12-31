# Does Kept come in front, and get the keyboard, however it is opened? Another window lies over the whole screen and was
# the last one used, by a real click, as on a PC someone works at. Then Kept is opened in every way there is, first by
# itself and then beside Dockt. -Old is an earlier version, only to see that these checks find the fault it had.
param([string]$Exe = ".\Kept.exe", [string]$Old = "", [string]$Dockt = "")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class F {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int how);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, int e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, int e);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint what, uint n, IntPtr p, uint how);
  [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW")] static extern bool Ask(uint what, uint n, out uint p, uint how);
  public static uint Lock() { uint n; Ask(0x2000, 0, out n, 0); return n; }
  public static void SetLock(int ms) { SystemParametersInfo(0x2001, 0, (IntPtr)ms, 2); }
  public static string Kind(IntPtr h) { var s = new StringBuilder(80); GetClassName(h, s, 80); return s.ToString(); }
  public static string Title(IntPtr h) { var s = new StringBuilder(200); GetWindowText(h, s, 200); return s.ToString(); }
  public static IntPtr[] Kepts() { var all = new System.Collections.Generic.List<IntPtr>(); IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, "KeptWindow", null)) != IntPtr.Zero) if (IsWindowVisible(h)) all.Add(h); return all.ToArray(); }
}
"@
[F]::SetProcessDPIAware() | Out-Null; $env:KEPT_QUIET = "1"; $env:DOCKT_QUIET = "1"; $script:fails = 0; $script:count = $true
function Check($ok, $what) { if ($ok) { "ok      $what" } elseif ($script:count) { "FAILED  $what"; $script:fails++ } else { "was so  not: $what" } }
function Tap($keys) { foreach ($k in $keys) { [F]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds 60 }; [array]::Reverse($keys); foreach ($k in $keys) { [F]::keybd_event($k, 0, 2, 0); Start-Sleep -Milliseconds 60 } }
function Shot($name) {
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $b = New-Object Drawing.Bitmap $s.Width, $s.Height; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose()
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Jpeg); "SHOT $name $([Convert]::ToBase64String($m.ToArray()))"
}
# The window someone works at, in a program of its own.
$code = 'Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $f = New-Object Windows.Forms.Form; $f.Text = "At work"; $f.BackColor = "SteelBlue"; $f.WindowState = "Maximized"; [Windows.Forms.Application]::Run($f)'
Start-Process powershell "-NoProfile", "-WindowStyle", "Hidden", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code)))
function Work { [F]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, [NullString]::Value, "At work") }
foreach ($n in 1..60) { if ((Work) -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 500 }
function Click-Work {
  # Brought up without taking part in it: put away and back by itself, then a real click into it.
  foreach ($try in 1..5) {
    if ([F]::GetForegroundWindow() -ne (Work)) { [F]::ShowWindowAsync((Work), 6) | Out-Null; Start-Sleep -Milliseconds 500; [F]::ShowWindowAsync((Work), 3) | Out-Null; Start-Sleep -Milliseconds 900 }
    $r = New-Object F+R; [F]::GetWindowRect((Work), [ref]$r) | Out-Null
    [F]::SetCursorPos([int](($r.l + $r.r) / 2), [int](($r.t + $r.b) / 2)) | Out-Null; Start-Sleep -Milliseconds 100; [F]::mouse_event(2, 0, 0, 0, 0); [F]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -Milliseconds 500
    if ([F]::GetForegroundWindow() -eq (Work)) { return }
  }
  "NOTE the window at work is not in front: $([F]::Kind([F]::GetForegroundWindow()))"
}
function Close-Kepts { foreach ($h in [F]::Kepts()) { [F]::PostMessage($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null }; Start-Sleep 1 }
function End-Kept { Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1 }
# One way of opening: Kept has to come in front, and to be there still a moment later.
function Way($what, $do) {
  Click-Work; $had = [F]::Kepts().Count; & $do | Out-Null; $clock = [Diagnostics.Stopwatch]::StartNew(); $came = -1
  while ($clock.ElapsedMilliseconds -lt 9000) { if ([F]::Kind([F]::GetForegroundWindow()) -eq "KeptWindow") { $came = $clock.ElapsedMilliseconds; break }; Start-Sleep -Milliseconds 20 }
  Start-Sleep -Milliseconds 1500; $h = [F]::GetForegroundWindow()
  Check ($came -ge 0 -and [F]::Kind($h) -eq "KeptWindow") "${what}: in front after $came ms, and a moment later [$([F]::Kind($h)) $([F]::Title($h))], windows of Kept $had, now $([F]::Kepts().Count)"
  if ([F]::Kind($h) -ne "KeptWindow") { Shot (("$script:tag $what") -replace '[^a-z0-9]+', '-') }
}
# Most programs that open a folder were not used last themselves. This script was, it pressed the keys and the mouse, and
# what it starts would have an easy time. So another one, which waits in the background, does the starting.
$go = "$PWD\front-go.txt"; Remove-Item $go -ErrorAction SilentlyContinue
$starter = 'while ($true) { if (Test-Path "GO") { Start-Sleep -Milliseconds 30; $l = @(Get-Content "GO"); Remove-Item "GO"; if ($l.Count -gt 1) { Start-Process $l[0] $l[1] } else { Start-Process $l[0] } }; Start-Sleep -Milliseconds 30 }'.Replace("GO", $go)
Start-Process powershell "-NoProfile", "-WindowStyle", "Hidden", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($starter)))
function Let-Start($file, $words) { [IO.File]::WriteAllLines($go, @(@($file, $words) | Where-Object { $_ })) }
# The dock's sign of one colour, pressed with the mouse: File Explorer's yellow, or Kept's black.
function Press-Sign($which) {
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $b = New-Object Drawing.Bitmap $s.Width, 60; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, $s.Height - 70, 0, 0, $b.Size); $g.Dispose(); $all = @()
  foreach ($x in ([int]($s.Width / 5))..([int]($s.Width * 4 / 5))) { $n = 0; foreach ($y in 0..19) { $c = $b.GetPixel($x, 3 * $y); if (($which -eq "yellow" -and $c.R -gt 235 -and $c.G -gt 170 -and $c.G -lt 225 -and $c.B -lt 110) -or ($which -eq "black" -and $c.R -lt 24 -and $c.G -lt 24 -and $c.B -lt 28)) { $n++ } }; if ($n -ge 4) { $all += $x } }
  # Dockt from 1.0.0 on shows Kept in the place of File Explorer: then that is the sign to press.
  if (-not $all -and $which -eq "yellow") { Write-Host "NOTE no yellow sign in the dock, Kept stands in its place"; Press-Sign "black"; return }
  if (-not $all) { Write-Host "NOTE no $which sign in the dock"; return }
  $x = $all[[int]($all.Count / 2)]; Write-Host "the $which sign is at $x"
  foreach ($y in 60, 45, 38) { [F]::SetCursorPos($x, $s.Height - $y) | Out-Null; Start-Sleep -Milliseconds 120 }; [F]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -Milliseconds 60; [F]::mouse_event(4, 0, 0, 0, 0)
}
$place = "$env:ProgramFiles\Kept"; New-Item -ItemType Directory -Force $place | Out-Null; $kept = "$place\Kept.exe"
function Ways($tag) {
  $script:tag = $tag; "--- $tag, Windows keeps the front for $([F]::Lock()) ms"
  End-Kept; Start-Process $kept "--start"; Start-Sleep 2
  Way "${tag}: Windows + E, Kept not running" { Tap @(0x5B, 0x45) }
  Way "${tag}: Windows + E, a window of Kept behind" { Tap @(0x5B, 0x45) }
  Close-Kepts
  Way "${tag}: Windows + E, Kept waiting without a window" { Tap @(0x5B, 0x45) }
  Way "${tag}: a folder from another program, a window behind" { Let-Start $kept "C:\Windows\Web" }
  foreach ($h in [F]::Kepts()) { [F]::ShowWindowAsync($h, 6) | Out-Null }; Start-Sleep 1
  Way "${tag}: a folder from another program, Kept minimised" { Let-Start $kept "C:\Windows\Media" }
  Way "${tag}: its icon, as a dock or Start runs it" { Let-Start $kept }
  Close-Kepts
  Way "${tag}: a folder through Windows, no window yet" { Let-Start "C:\Windows\Fonts\.." }
  Way "${tag}: a folder that Windows opens in File Explorer" { Let-Start "explorer.exe" "C:\Windows\Web" }
  End-Kept
  Way "${tag}: a folder, Kept not running" { Let-Start $kept "C:\Windows\Web" }
}
function Beside-Dockt($tag) {
  $env:DOCKT_FOLDER = "$PWD\front-dockt"; $env:KASHKOOL_STYLE = "$PWD\front-style"; New-Item -ItemType Directory -Force $env:DOCKT_FOLDER, $env:KASHKOOL_STYLE | Out-Null
  [IO.File]::WriteAllText("$env:DOCKT_FOLDER\settings.txt", "look=Windows`r`ndock=1`r`ntiling=1`r`nlayout=0`r`ntile_used=1`r`nwin_key=1`r`n")
  Start-Process $Dockt; Start-Sleep 9; Ways "$tag beside Dockt"
  # From Dockt's own search: the Windows key, a name, Enter.
  foreach ($how in "not running", "a window behind") {
    if ($how -eq "not running") { End-Kept }
    Way "$tag beside Dockt: Kept from its search, $how" { Tap @(0x5B); Start-Sleep 2; [Windows.Forms.SendKeys]::SendWait("kept"); Start-Sleep 2; [Windows.Forms.SendKeys]::SendWait("{ENTER}") }
  }
  Way "$tag beside Dockt: Kept's sign in the dock, a window behind" { Press-Sign "black" }
  foreach ($h in [F]::Kepts()) { [F]::ShowWindowAsync($h, 6) | Out-Null }; Start-Sleep 1
  Way "$tag beside Dockt: Kept's sign in the dock, minimised" { Press-Sign "black" }
  Shot "$tag-dockt"; Close-Kepts
  Way "$tag beside Dockt: File Explorer's sign in the dock, no window yet" { Press-Sign "yellow" }
  Way "$tag beside Dockt: File Explorer's sign in the dock, a window behind" { Press-Sign "yellow" }
  [F]::PostMessage([F]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, "Dockt", [NullString]::Value), 0x10, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep 3
  Get-Process Dockt -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
}
# A search finds programs by their entry in Start.
$link = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Kept.lnk"); $link.TargetPath = $kept; $link.Save()
"Windows keeps the front for $([F]::Lock()) ms here"; [F]::SetLock(200000)
foreach ($which in @(@($Old, "before"), @($Exe, "now"))) {
  if (-not $which[0]) { continue }
  $script:count = $which[1] -eq "now"; End-Kept; Copy-Item $which[0] $kept -Force
  Start-Process $kept "--default"; Start-Sleep 5 # not -Wait: that waits for the helper too, which stays
  Ways $which[1]
  if ($Dockt) { Beside-Dockt $which[1] }
}
"$script:fails failed"; exit $script:fails
