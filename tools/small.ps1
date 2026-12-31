# A window of Kept as small as an arranger of windows makes it: does it take every size it is given, down to the
# smallest, and stay alive in all of them? With -Pictures every style is shown in seven sizes, to be looked at.
param([string]$Exe = ".\Kept.exe", [switch]$Pictures)
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, int e);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string c, string n);
  public static bool Menu() { return FindWindowW("KeptMenu", null) != IntPtr.Zero; }
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr value, uint flags);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out R r, int s);
  public static int[] Seen(IntPtr h) { R r; DwmGetWindowAttribute(h, 9, out r, 16); return new int[] { r.l, r.t, r.r, r.b }; }
  public static int[] Size(IntPtr h) { R r; GetWindowRect(h, out r); return new int[] { r.r - r.l, r.b - r.t }; }
}
"@
[M]::SetProcessDPIAware() | Out-Null; $env:KEPT_QUIET = "1"; $env:KASHKOOL_STYLE = "$PWD\small-style"; $fails = 0
[M]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Aside { [M]::SetCursorPos(1020, 700) | Out-Null }
$work = "C:\Studio"; New-Item -ItemType Directory -Force "$work\Clients", "$work\Exports", "$work\Brand" | Out-Null
foreach ($c in @("Poster A2", 217, 119, 87, 900, 1200), @("Web banner", 40, 95, 184, 1600, 800), @("Cups", 80, 160, 90, 1000, 1000), @("Shipping box", 160, 80, 200, 1200, 900)) {
  $b = New-Object Drawing.Bitmap $c[4], $c[5]; $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb($c[1], $c[2], $c[3])); $g.FillEllipse([Drawing.Brushes]::White, $c[4] / 4, $c[5] / 4, $c[4] / 2, $c[5] / 2); $b.Save("$work\$($c[0]).png")
}
foreach ($n in "Brand guidelines.pdf", "Meeting notes.txt", "Launch film.mp4") { Set-Content "$work\$n" $n }
function Open($lines, $where = $work) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $data = "$env:LOCALAPPDATA\Kept"; New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]](@("seen=1", "offered=1", "chosen=1", "pin=C:\Studio\Clients") + $lines))
  $script:p = Start-Process $Exe "`"$where`"" -PassThru; foreach ($n in 1..60) { $script:p.Refresh(); if ($script:p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 250 }
  Start-Sleep 2; $script:h = $script:p.MainWindowHandle; [M]::SetForegroundWindow($script:h) | Out-Null
}
function Sized($w, $t, $wait = 600) { [M]::SetWindowPos($script:h, [IntPtr]::Zero, 20, 20, $w, $t, 0x14) | Out-Null; Start-Sleep -Milliseconds $wait }
function Take { $s = [M]::Seen($script:h); $b = New-Object Drawing.Bitmap ($s[2] - $s[0]), ($s[3] - $s[1]); $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($s[0], $s[1], 0, 0, $b.Size); $g.Dispose(); $b }
# Several windows beside one another in one picture, in the order they were taken.
function Sheet($name, $all) {
  $sheet = New-Object Drawing.Bitmap 1400, 860; $g = [Drawing.Graphics]::FromImage($sheet); $g.Clear([Drawing.Color]::FromArgb(96, 104, 112)); $x = 12; $y = 12; $row = 0
  foreach ($b in $all) { if ($x + $b.Width -gt 1390) { $x = 12; $y += $row + 12; $row = 0 }; $g.DrawImageUnscaled($b, $x, $y); $x += $b.Width + 12; $row = [Math]::Max($row, $b.Height) }
  $m = New-Object IO.MemoryStream; $sheet.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
$sizes = @(620, 440), @(500, 400), @(400, 330), @(330, 290), @(290, 400), @(240, 230), @(200, 150)

Open @("kit_style=Windows", "kit_style_dark=1", "view=0`t0`t0`t0"); Aside
$all = @(); foreach ($s in $sizes) { Sized $s[0] $s[1]; $is = [M]::Size($h); Check ($is[0] -le $s[0] + 1 -and $is[1] -le $s[1] + 1) "a window asked to be $($s -join ' x ') is $($is -join ' x ')"; $all += Take }
Sheet "small-details" $all
# Smaller and larger again at every step, in all the ways files are shown, and something typed and opened in between.
foreach ($view in "^+6", "^+2", "^+8") {
  Sized 900 640; Keys $view 700
  foreach ($w in 860, 610, 570, 550, 530, 470, 440, 390, 345, 335, 305, 295, 255, 200) { Sized $w ([int]($w * 0.75)) 70 }
  foreach ($w in 230, 300, 420, 560, 640) { Sized $w ([int]($w * 0.7)) 70 }
  $p.Refresh(); Check (-not $p.HasExited -and -not [M]::IsHungAppWindow($h)) "alive after every size with $view"
}
Keys "^+2" 700; $all = @(); foreach ($s in $sizes) { Sized $s[0] $s[1]; $all += Take }; Sheet "small-icons" $all
Keys "^+6" 500; Sized 330 330; $all = @(); Keys "^f" 500; Keys "poster" 1500; $all += Take; Keys "{ESC}" 500; Keys "{ESC}" 500; Keys "^l" 500; $all += Take; Keys "{ESC}" 500
Keys "^," 1200; $all += Take; Keys "{ESC}" 700; Keys "poster" 700; Keys " " 1800; $all += Take; Keys "{ESC}" 700; Sized 200 150; Keys "^," 1200; $all += Take
$s = [M]::Seen($h); [M]::SetCursorPos($s[0] + 100, $s[1] + 110) | Out-Null; foreach ($i in 1..15) { [M]::mouse_event(0x800, 0, 0, -120, 0); Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 700; $all += Take; Keys "{ESC}" 700
Sized 270 250; Keys "^," 1200; $all += Take; Keys "{ESC}" 700
Sized 420 330; Keys "^," 1200; $all += Take; Keys "{ESC}" 700
Sized 320 330; $s = [M]::Seen($h); [M]::SetCursorPos($s[0] + 26, $s[1] + 66) | Out-Null; Start-Sleep -Milliseconds 200; [M]::mouse_event(2, 0, 0, 0, 0); [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 2
Check ([M]::Menu()) "the folders at the side open as a menu where there is no room for them"
$b = New-Object Drawing.Bitmap 420, 640; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $all += $b; Keys "{DOWN}{ENTER}" 1500; Aside; $all += Take
Sheet "small-used" $all
$p.Refresh(); Check (-not $p.HasExited) "and it is still there"
# More folders at the side than there is room for: the wheel brings the last of them, and the keys do as well.
$pins = foreach ($n in "Archive", "Briefs", "Colour tests", "Drafts", "Films", "Invoices", "Labels", "Menus", "Packaging", "Posters") { New-Item -ItemType Directory -Force "$work\Pinned\$n" | Out-Null; "pin=$work\Pinned\$n" }
Open (@("kit_style=Windows", "kit_style_dark=1", "view=0`t0`t0`t0") + $pins); Sized 900 460; $all = @(Take)
function Title { $script:p.Refresh(); $script:p.MainWindowTitle }
$s = [M]::Seen($h); [M]::SetCursorPos($s[0] + 90, $s[1] + 300) | Out-Null; Start-Sleep -Milliseconds 300
foreach ($i in 1..12) { [M]::mouse_event(0x800, 0, 0, -120, 0); Start-Sleep -Milliseconds 50 }; Start-Sleep -Milliseconds 900; $all += Take
[M]::SetCursorPos($s[0] + 90, $s[3] - 50) | Out-Null; Start-Sleep -Milliseconds 300; [M]::mouse_event(2, 0, 0, 0, 0); [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 2
Check ((Title) -like "Network*") "the last folder at the side is reached with the wheel: $(Title)"
foreach ($i in 1..12) { [M]::mouse_event(0x800, 0, 0, 120, 0); Start-Sleep -Milliseconds 50 }; Start-Sleep -Milliseconds 900
[M]::SetCursorPos($s[0] + 90, $s[1] + 160) | Out-Null; Start-Sleep -Milliseconds 300; [M]::mouse_event(2, 0, 0, 0, 0); [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 2; $all += Take
Check ((Title) -like "This PC*") "and the first one again: $(Title)"
Sheet "small-side" $all
if ($Pictures) {
  foreach ($style in "Windows", "Mac", "Liquid Glass", "Aero", "Clear", "Linux", "Kashkool", "Frosted") {
    $all = @(); Open @("kit_style=$style", "kit_style_dark=1", "view=0`t0`t0`t0"); Aside; foreach ($s in $sizes) { Sized $s[0] $s[1]; $all += Take }; Sheet "style-$($style.ToLower().Replace(' ', '-'))" $all
  }
  # Styles someone made, worn and as cards on the style page.
  $made = @("name=Night sea;base=Frosted;colour=2EC4B6;ground=0B2A3C;clear=0.35;blur=30;grain=0.6", "name=Warm paper;base=Windows;colour=B5532A;ground=F7E7D0;dark=0;round=20;line=2;line_colour=B5532A", "name=Neon;base=Linux;colour=FF3EA5;ground=140A24;text=FFD6F0;capitals=1;line=3;round=12", "name=Pane;base=Windows;colour=6C5CE7;clear=0.6;dark=1", "name=Poster;base=Kashkool;colour=D7263D;ground=FFF3C4;dark=0;bold=1", "name=~646.~62F.~648.~621.;base=Mac;colour=5AA469;ground=20302A;dark=1")
  New-Item -ItemType Directory -Force $env:KASHKOOL_STYLE | Out-Null; [IO.File]::WriteAllLines("$env:KASHKOOL_STYLE\own.txt", $made); $k = 0
  foreach ($m in $made) {
    $k++; $base = if ($m -match "base=([^;]+)") { $matches[1] }; $colour = if ($m -match ";colour=([^;]+)") { $matches[1] }; $dark = if ($m -match ";dark=(\d)") { $matches[1] } else { "1" }
    $all = @(); Open @("kit_style=$base", "kit_style_colour=$colour", "kit_style_dark=$dark", "kit_style_made=$m", "view=0`t0`t0`t0"); Aside; Sized 640 420; $all += Take; Keys "^+2" 700; $all += Take; Keys "^," 1200; $all += Take; Sized 330 330; $all += Take; Keys "{ESC}" 700; $all += Take; Sheet "made-$k" $all
    $p.Refresh(); Check (-not $p.HasExited) "alive in a style someone made: $k"
  }
  # Chosen on the page itself with the keys: the last one of the eight, then the one below it.
  Open @("kit_style=Windows", "kit_style_dark=1"); Aside; Sized 640 700; Keys "^," 1200; Keys "{DOWN}" 300; Keys "{DOWN}" 300; Keys "{ENTER}" 1500; $all = @(Take)
  $f = "$env:LOCALAPPDATA\Kept\settings.txt"; $now = @(Get-Content $f | Where-Object { $_ -like "kit_style*" }) -join " "; Check ($now -match "kit_style=Frosted .*kit_style_made=name=Night sea") "a style someone made is worn from the page: $now"
  Keys "^z" 1500; $now = @(Get-Content $f | Where-Object { $_ -like "kit_style*" }) -join " "; Check ($now -match "kit_style=Windows " -and $now -notmatch "Night sea") "and Undo brings back what was before: $now"; $all += Take; Sheet "made-chosen" $all
  $all = @(); Open @("kit_style=Mac", "kit_style_dark=0", "view=96`t0`t0`t0", "language=ar"); Aside; foreach ($s in $sizes) { Sized $s[0] $s[1]; $all += Take }; Sheet "arabic" $all
  $all = @(); Open @("kit_style=Windows", "kit_style_dark=1") "::pc"; Aside; foreach ($s in $sizes) { Sized $s[0] $s[1]; $all += Take }; Sheet "disks" $all
}
"$fails failed"; exit $fails
