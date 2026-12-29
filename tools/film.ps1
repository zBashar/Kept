# Takes pictures of the window step by step over coloured wallpapers, for the films. The sample files come from the branch
# "pictures", so that they are not carried here. Runs only when a commit asks for it with [pictures], and publishes nothing.
param([string]$Exe = ".\Kept.exe")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr value, uint flags);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int what, out R r, int size);
  public static string Seen(IntPtr h) { R r; DwmGetWindowAttribute(h, 9, out r, 16); return r.l + " " + r.t + " " + r.r + " " + r.b; }
}
"@
[W]::SetProcessDPIAware() | Out-Null
[W]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
# A larger screen where the machine gives one.
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force -ErrorAction Stop | Out-Null } catch { "the screen stays as it is: $_" }
Start-Sleep 3
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
"screen $($screen.Width) x $($screen.Height)"
$big = $screen.Width -ge 1900
# Everything is drawn one and a half times as fine on the larger screen.
$s = if ($big) { 1.5 } else { 1.0 }
if ($big) { $env:KEPT_DPI = "144" }
$left = 260; $top = 206; $wide = 1400; $tall = 815
function Shot($name, $all = $false) {
  $b = New-Object Drawing.Bitmap $screen.Width, $screen.Height
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $r = if ($all) { New-Object Drawing.Rectangle 0, 0, $screen.Width, ($screen.Height - 48) } else { New-Object Drawing.Rectangle $left, $top, $wide, $tall }
  $c = $b.Clone($r, [Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $m = New-Object IO.MemoryStream; $codec = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq "image/jpeg" }
  $q = New-Object Drawing.Imaging.EncoderParameters 1; $q.Param[0] = New-Object Drawing.Imaging.EncoderParameter ([Drawing.Imaging.Encoder]::Quality), ([int64]95)
  $c.Save($m, $codec, $q)
  "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
# A place in the window, given as in a window 1000 wide at 10, 10 without enlargement.
function Click($x, $y, $wait = 500) { [W]::SetCursorPos($left + ($x - 10) * $s, $top + ($y - 10) * $s) | Out-Null; Start-Sleep -Milliseconds 80; [W]::mouse_event(2,0,0,0,0); [W]::mouse_event(4,0,0,0,0); Start-Sleep -Milliseconds $wait }
function Aside { [W]::SetCursorPos($screen.Width - 5, $screen.Height - 60) | Out-Null; Start-Sleep -Milliseconds 300 }

# The folder: the work of a small studio for a coffee roaster.
$work = "C:\Studio"
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$work\Clients\Dune Coffee", "$work\Clients\Harbour Books", "$work\Brand", "$work\Exports", "$work\Fonts" | Out-Null
$from = "$PSScriptRoot\..\portfolio\tests\portfolio"
foreach ($n in "Brand guidelines.pdf", "Launch film.mp4", "Poster A2.png", "Poster in frame.jpg", "Products.jpg", "Web banner.jpg", "Cups.jpg", "Shipping box.jpg", "Exports for print.zip") { Copy-Item "$from\$n" "$work\$n" }
Copy-Item "$from\Bag House.jpg", "$from\Bag No 07.jpg", "$from\Bag Slow mornings.jpg" "$work\Brand"
Copy-Item "$from\Poster A2.png", "$from\Web banner.jpg", "$from\Products.jpg" "$work\Exports"
Copy-Item "$from\Cups.jpg", "$from\Shipping box.jpg" "$work\Clients\Dune Coffee"
Copy-Item "$from\Poster in frame.jpg" "$work\Clients\Harbour Books\Wall poster.jpg"
Set-Content "$work\Meeting notes.txt" "Thursday: packaging colours, second round.`nSend the poster proofs to print by Monday.`nAsk about the menu boards for the new shop."
Set-Content "$work\Fonts\Licences.txt" "Open licences for the brand's two typefaces."
$days = @{ "Brand guidelines.pdf" = 2; "Launch film.mp4" = 6; "Poster A2.png" = 1; "Poster in frame.jpg" = 3; "Products.jpg" = 9; "Web banner.jpg" = 12; "Cups.jpg" = 5; "Shipping box.jpg" = 34; "Exports for print.zip" = 0; "Meeting notes.txt" = 4; "Clients" = 40; "Brand" = 21; "Exports" = 0; "Fonts" = 58 }
foreach ($n in $days.Keys) { (Get-Item "$work\$n").LastWriteTime = (Get-Date).AddDays(-$days[$n]).AddMinutes(-37 * $days[$n] - 12) }
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced HideFileExt 1 -ErrorAction SilentlyContinue

function Open($lines) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $data = "$env:LOCALAPPDATA\Kept"; Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]](@("seen=1", "offered=1", "chosen=1", "pin=C:\Studio\Clients", "pin=C:\Studio\Exports", "color=EE8B3A c:\studio\clients", "color=57B26A c:\studio\exports", "color=4C8DF0 c:\studio\brand", "tag=1 C:\Studio\Poster A2.png", "tag=4 C:\Studio\Brand guidelines.pdf", "tag=16 C:\Studio\Launch film.mp4", "tag=1 C:\Studio\Products.jpg", "tag=1 C:\Studio\Cups.jpg") + $lines))
  $script:p = Start-Process $Exe "`"$work`"" -PassThru; Start-Sleep 5; $script:p.Refresh()
  [W]::MoveWindow($script:p.MainWindowHandle, $left, $top, $wide, $tall, $true) | Out-Null; [W]::SetForegroundWindow($script:p.MainWindowHandle) | Out-Null; Start-Sleep 2
  "opened: $($script:p.MainWindowTitle)"
  "WINDOW $([W]::Seen($script:p.MainWindowHandle))"
}


$back = New-Object Windows.Forms.Form; $back.FormBorderStyle = "None"; $back.StartPosition = "Manual"; $back.Bounds = $screen; $back.ShowInTaskbar = $false; $back.BackgroundImageLayout = "Stretch"
function Wall($name) { $back.BackgroundImage = [Drawing.Image]::FromFile((Resolve-Path "$PSScriptRoot\stage\$name.jpg")); $back.Show(); $back.Refresh(); [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 400 }
$look = @("kit_style=Liquid Glass", "kit_style_dark=1")
$icons = "view=176`t0`t0`t0"

Wall "indigo"; Open ($look + $icons + "preview=0"); [Windows.Forms.Application]::DoEvents()
Aside; Shot "look-0"
Keys "products" 3000; Aside; Shot "look-1"; Keys " " 3000; Aside; Shot "look-2"; Keys "{RIGHT}" 2500; Aside; Shot "look-3"; Keys "{ESC}" 1200
Keys "brand g" 2500; Aside; Shot "pdf-0"; Keys " " 5000; Aside; Shot "pdf-1"; Keys "{PGDN}" 1800; Aside; Shot "pdf-2"; Keys "{PGDN}" 1800; Aside; Shot "pdf-3"; Keys "{ESC}" 1200
Wall "green"; Open ($look + $icons + "preview=0"); [Windows.Forms.Application]::DoEvents()
Keys "^+8" 2500; Keys "cups" 3000; Aside; Shot "gal-0"; foreach ($n in 1..6) { Keys "{RIGHT}" 1800; Aside; Shot "gal-$n" }
Wall "teal"; Open ($look + "view=-1`t0`t0`t0"); [Windows.Forms.Application]::DoEvents(); Aside; Shot "col-0"
Keys "clients" 1500; Aside; Shot "col-1"; Keys "{RIGHT}" 1500; Aside; Shot "col-2"; Keys "{RIGHT}" 1500; Aside; Shot "col-3"; Keys "cups" 2500; Aside; Shot "col-4"
Wall "magenta"; Open ($look + "view=0`t0`t0`t0"); [Windows.Forms.Application]::DoEvents(); Aside; Shot "find-0"
Keys "^f" 800; Shot "find-1"; $k = 2; foreach ($c in "p", "o", "s", "t", "e", "r") { Keys $c 1500; Aside; Shot "find-$k"; $k++ }; Keys "{ESC}" 1000
Wall "amber"; Keys "^f" 600; Keys "tag:red" 4000; Aside; Shot "tag-1"; Keys "{ESC}" 1000; Aside; Shot "tag-0"
Wall "crimson"; Open ($look + "view=128`t0`t0`t0"); [Windows.Forms.Application]::DoEvents(); Keys "exports for" 1500; Aside; Shot "zip-0"; Keys "{ENTER}" 3000; Aside; Shot "zip-1"; Keys "print" 1000; Keys "{ENTER}" 3000; Aside; Shot "zip-2"
Wall "green"; Open ($look + "view=0`t0`t0`t0"); [Windows.Forms.Application]::DoEvents(); Keys "products" 1200; Aside; Shot "group-0"; Click 410 122 1200; Shot "group-1"; Keys "{UP}{UP}{UP}{ENTER}" 2500; Keys "{HOME}" 800; Aside; Shot "group-2"
Wall "amber"; Open ($look + $icons + "preview=1" + "language=ar"); [Windows.Forms.Application]::DoEvents(); Keys "products" 4000; Aside; Shot "arabic"
Wall "violet"
foreach ($style in "Windows", "Mac", "Liquid Glass", "Aero", "Clear", "Linux", "Kashkool", "Frosted") {
  foreach ($dark in 1, 0) {
    Open @("kit_style=$style", "kit_style_dark=$dark", $icons, "preview=1"); [Windows.Forms.Application]::DoEvents()
    Keys "products" 3500; Aside; Shot "style-$($style.ToLower().Replace(' ', '-'))-$(if ($dark) { 'dark' } else { 'light' })"
  }
}
Wall "teal"; Open ($look + $icons + "preview=0"); [Windows.Forms.Application]::DoEvents(); Keys "products" 1500; Keys "^+e" 4000; Aside; Shot "beside" $true
# Kept as the Save window of Notepad.
Wall "magenta"; Open ($look + "view=0`t0`t0`t0" + "dialogs=1"); [Windows.Forms.Application]::DoEvents()
$np = Start-Process notepad -PassThru; Start-Sleep 4; $np.Refresh(); (New-Object -ComObject WScript.Shell).AppActivate($np.Id) | Out-Null; Start-Sleep 1
Keys "Opening on Thursday" 500; Keys "^s" 3000
foreach ($n in 1..25) { $h = [W]::GetForegroundWindow(); $t = New-Object Text.StringBuilder 300; [W]::GetWindowText($h, $t, 300) | Out-Null; if ("$t" -like "* - Kept") { break }; Start-Sleep 1 }
Start-Sleep 2; "for the Save window: $t"
[W]::MoveWindow($h, $left, $top, $wide, $tall, $true) | Out-Null; Start-Sleep 2; Keys "^a" 300; Keys "Opening invitation.txt" 800; Keys "^l" 800; Keys "c:\studio{ENTER}" 3000; Aside; Shot "save"
Get-Process notepad, Kept -ErrorAction SilentlyContinue | Stop-Process -Force
"pictures done"
