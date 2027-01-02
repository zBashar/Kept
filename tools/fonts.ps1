# The look at fonts and installers with the space bar: are they shown, does Install put a font in place for real, does
# Remove take it off again, and does nothing of an installer run by itself? The pictures are there to be looked at.
param([string]$Exe = ".\Kept.exe", [int]$Often = 0, [int]$Kind = 0) # Often: opens the settings of a fresh Kept so many times more
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, int e);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr value, uint flags);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; }
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint how, uint ms, out IntPtr r);
  // A machine whose disk stands still for a while is waited for; stall.ps1 writes down how long that was.
  public static void Wait(IntPtr h) { IntPtr r; if (h != IntPtr.Zero) SendMessageTimeout(h, 0, IntPtr.Zero, IntPtr.Zero, 0, 20000, out r); }
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref P p);
  public static int[] Inside(IntPtr h) { R r; P p = new P(); GetClientRect(h, out r); ClientToScreen(h, ref p); return new int[] { p.x, p.y, r.r, r.b }; }
}
"@
[M]::SetProcessDPIAware() | Out-Null; $env:KEPT_QUIET = "1"; $env:KASHKOOL_STYLE = "$PWD\fonts-style"; $fails = 0
[M]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
$stalls = "$env:TEMP\kept-stalls.txt"; Start-Process pwsh "-NoProfile -File `"$PSScriptRoot\stall.ps1`" -With $PID -Out `"$stalls`"" -WindowStyle Hidden
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds 100; [M]::Wait($h); Start-Sleep -Milliseconds $wait }
$work = "C:\Studio"; $fonts = "$work\Fonts"; $apps = "$work\Installers"; New-Item -ItemType Directory -Force $fonts, $apps | Out-Null
$from = "https://raw.githubusercontent.com/google/fonts/main/ofl"
Invoke-WebRequest "$from/rubik/Rubik%5Bwght%5D.ttf" -OutFile "$fonts\Rubik-VariableFont_wght.ttf"
Invoke-WebRequest "$from/amiri/Amiri-Regular.ttf" -OutFile "$fonts\Amiri-Regular.ttf"
Invoke-WebRequest "https://cdn.jsdelivr.net/npm/@fontsource/lobster/files/lobster-latin-400-normal.woff2" -OutFile "$fonts\Lobster.woff2"
Copy-Item "C:\Windows\Fonts\bahnschrift.ttf" "$fonts\Bahnschrift.ttf"; Copy-Item "C:\Windows\Fonts\cambria.ttc" "$fonts\Cambria.ttc"; Copy-Item "C:\Windows\Fonts\webdings.ttf" "$fonts\Webdings.ttf"
Set-Content "$fonts\Broken.ttf" "this is no font"
Copy-Item "C:\Windows\regedit.exe" "$apps\Registry.exe"
$edge = "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"; if (Test-Path $edge) { Copy-Item $edge "$apps\Browser Setup.exe" }
$msi = Get-ChildItem C:\Windows\Installer\*.msi -ErrorAction SilentlyContinue | Sort-Object Length | Select-Object -First 1; if ($msi) { Copy-Item $msi.FullName "$apps\Package.msi" }
if (Test-Path "$apps\Browser Setup.exe") { $bytes = [IO.File]::ReadAllBytes("$apps\Browser Setup.exe"); $bytes[40000] = $bytes[40000] -bxor 255; [IO.File]::WriteAllBytes("$apps\Changed.exe", $bytes) }
function Open($where, $lines = @()) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $data = "$env:LOCALAPPDATA\Kept"; New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]](@("seen=1", "offered=1", "chosen=1", "extensions=1", "view=0`t0`t0`t0") + $lines))
  $script:p = Start-Process $Exe "`"$where`"" -PassThru; foreach ($n in 1..60) { $script:p.Refresh(); if ($script:p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 250 }
  Start-Sleep 2; $script:h = $script:p.MainWindowHandle; [M]::SetForegroundWindow($script:h) | Out-Null
  [M]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, 1016, 712, 0x14) | Out-Null; [M]::SetCursorPos(1020, 760) | Out-Null; Start-Sleep -Milliseconds 700
}
function Shot($name) {
  $s = [M]::Inside($h); $b = New-Object Drawing.Bitmap $s[2], $s[3]; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($s[0], $s[1], 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
function Click($x, $y, $wait = 900) { $s = [M]::Inside($h); [M]::SetCursorPos($s[0] + $x, $s[1] + $y) | Out-Null; Start-Sleep -Milliseconds 200; [M]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -Milliseconds 60; [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -Milliseconds 100; [M]::Wait($h); Start-Sleep -Milliseconds $wait }
# Where the card of a font lies: as wide as 780, 94 % of the window high, 720 at most.
function Card { $s = [M]::Inside($h); $w = [Math]::Min($s[2] * 0.92, 780); $t = [Math]::Min($s[3] * 0.94, 720); @((($s[2] - $w) / 2), (($s[3] - $t) / 2), (($s[2] + $w) / 2), (($s[3] + $t) / 2)) }
function Listed($name) { $k = Get-Item "HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Fonts" -ErrorAction SilentlyContinue; if ($k) { foreach ($n in $k.GetValueNames()) { if ($n -like "$name*") { "$n = $($k.GetValue($n))" } } } }
function Look($name) { Keys "{ESC}" 300; Keys $name 1500; Keys " " 2500 }

function Fonts-Cold { # what Windows knows of the fonts is taken from it, as on the first start after an update
  if ($Kind -eq 0) { return }; Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
  Set-Service FontCache -StartupType $(if ($Kind -eq 1) { "Disabled" } else { "Automatic" }); Stop-Service FontCache, FontCache3.0.0.0 -Force -ErrorAction SilentlyContinue
  Remove-Item "$env:windir\ServiceProfiles\LocalService\AppData\Local\FontCache\*", "$env:windir\System32\FNTCACHE.DAT" -Recurse -Force -ErrorAction SilentlyContinue; "font cache: $((Get-Service FontCache).Status)"
}
function Settings-Often($n) { foreach ($i in 1..$n) { Fonts-Cold; Open $work @("kit_style=$(("Windows", "Frosted", "Linux", "Mac")[$i % 4])", "language=$(("en", "ar")[$i % 2])"); "settings $i at $(Get-Date -Format HH:mm:ss)"; Keys "^," 2500; Click 862 118 1500 } }
if ($Often) { Settings-Often 4 }
Open $fonts; Look "Rub"; Shot "font-variable"
$c = Card; Click ($c[2] - 60) ($c[1] + 57) 4000; $now = Listed "Rubik"; Check $now "Install puts the font among those of Windows: $now"
$file = ($now -split " = ")[1]; Check ($file -and (Test-Path $file)) "and its file is there: $file"
Add-Type -AssemblyName PresentationCore; Shot "font-installed"
Click (($c[0] + $c[2]) / 2 + 150) ($c[1] + 143); Shot "font-slider"
Keys "DUNE coffee 2027" 900; Shot "font-own-words"
Keys "^a" 200; $own = [string][char]0x0642 + [char]0x0647 + [char]0x0648 + [char]0x0629 + " DUNE " + [char]0x4E2D; Set-Clipboard $own; Check ((Get-Clipboard) -eq $own) "the words are copied"; Keys "^v" 900; Shot "font-pasted-at-once"; Start-Sleep 3; Shot "font-own-arabic"; Set-Clipboard "Pasted 123"; Keys "^a" 200; Keys "^v" 900; Shot "font-pasted-plain"; Keys "^a" 200; Keys $own 900; Shot "font-typed-arabic"
Keys "^a" 200; Keys "{DEL}" 300; Keys "{ESC}" 400
Click ($c[2] - 60) ($c[1] + 57) 4000; $now = Listed "Rubik"; Check (-not $now) "Remove takes it off again: $now"; Check ($file -and -not (Test-Path $file)) "and its copy is gone"; Shot "font-removed"
foreach ($f in @("Ami", "font-arabic"), @("Bah", "font-two-sliders"), @("Cam", "font-collection"), @("Lob", "font-web"), @("Web", "font-signs"), @("Bro", "font-broken")) { Open $fonts; Look $f[0]; Shot $f[1]; $p.Refresh(); Check (-not $p.HasExited) "alive with $($f[1])" }
Open $fonts @("preview=1", "pane=300"); Keys "Ami" 2500; Shot "font-pane"
Open $fonts; Keys "^a" 800; Shot "fonts-selected"; [M]::SetForegroundWindow($h) | Out-Null; Keys "+{F10}" 3500; Shot "fonts-menu"; Keys "{ESC}" 300
Open $fonts @("kit_style=Mac", "kit_style_dark=0", "language=ar"); Look "Rub"; Shot "font-mac-arabic"
Open $fonts @("kit_style=Kashkool", "kit_style_dark=1"); Look "Rub"; Shot "font-kashkool"
# A chosen folder is seen on the selection, also where both are blue.
foreach ($dark in 0, 1) { Open $work @("kit_style=Mac", "kit_style_dark=$dark"); Keys "^a" 800; Shot "mac-chosen-$dark"; Keys "^+2" 1500; Shot "mac-chosen-large-$dark" }
Open $fonts; Look "Rub"; [M]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 340, 340, 0x14) | Out-Null; Start-Sleep 1; Shot "font-small"
$before = @(Get-Process).Count
foreach ($f in @("Bro", "setup-signed"), @("Cha", "setup-changed"), @("Pac", "setup-msi"), @("Reg", "setup-windows")) { Open $apps; Look $f[0]; Start-Sleep 2; Shot $f[1] }
Check (-not (Get-Process msiexec, regedit, Registry, "Browser Setup" -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$apps*" })) "looking at installers starts none of them"
Open $work; Keys "^," 1500; Shot "sheet"; Click 862 118 1500; Shot "sheet-about"
$p.Refresh(); Check (-not $p.HasExited) "and Kept is still there"
# Backup, Reset and Restore under About, pressed as a person does. A reset and a restore want a second press.
$file = "$env:LOCALAPPDATA\Kept\settings.txt"
function Worn { (@(Get-Content $file -ErrorAction SilentlyContinue | Where-Object { $_ -like "kit_style=*" }) -join " ") -replace "kit_style=" }
function Again { # Kept has started itself again: find it, bring it to the same place, open About
  Start-Sleep 6; $script:p = Get-Process Kept -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1; if (-not $script:p) { return $false }
  $script:h = $script:p.MainWindowHandle; [M]::SetForegroundWindow($script:h) | Out-Null; [M]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, 1016, 712, 0x14) | Out-Null; Start-Sleep 1; $true
}
Open $work @("kit_style=Frosted", "kit_style_dark=1"); Keys "^," 1500; Click 862 118 1500; Click 658 248 2000; Shot "backup-saved"
$zip = @(Get-ChildItem ([Environment]::GetFolderPath("MyDocuments")) -Filter "Kept backup *.zip"); Check ($zip.Count -eq 1) "Save a backup puts one file among the documents: $($zip.Name)"
if ($zip.Count) { Check ((tar -tf $zip[0].FullName) -contains "settings.txt") "and it is an ordinary zip with the settings" }
Click 650 440 1000; Shot "reset-asked"; Check ((Worn) -eq "Frosted") "one press resets nothing: $(Worn)"
Click 650 440 500; $there = Again; Check ($there -and (Worn) -ne "Frosted") "the second press resets the settings and Kept is back: [$(Worn)]"; Shot "reset-done"
Keys "{ESC}" 500; Keys "^," 1500; Click 862 118 1500; Shot "restore-offered"; Click 660 337 1000; Shot "restore-asked"; Click 660 337 500; $there = Again; Check ($there -and (Worn) -eq "Frosted") "a backup brings the settings back: [$(Worn)]"; Shot "restore-done"
if ($Often) { Settings-Often $Often }
Get-Content $stalls
"$fails failed"; exit $fails
