# Takes a picture of the same window in every style, for films and front pages. The sample files come from the branch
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
$left = if ($big) { 200 } else { 10 }; $top = if ($big) { 8 } else { 10 }
$wide = [int](1000 * $s); $tall = [int](672 * $s) # above the taskbar of Windows
function Shot($name) {
  $b = New-Object Drawing.Bitmap $screen.Width, $screen.Height
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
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
foreach ($n in "Brand guidelines.pdf", "Poster artwork.ai", "Packaging.psd", "Launch film.mp4", "Poster A2.png", "Poster in frame.jpg", "Products.jpg", "Web banner.jpg", "Cups.jpg", "Shipping box.jpg", "Exports for print.zip") { Copy-Item "$from\$n" "$work\$n" }
Copy-Item "$from\Bag House.jpg", "$from\Bag No 07.jpg", "$from\Bag Slow mornings.jpg", "$from\Poster artwork.ai" "$work\Brand"
Copy-Item "$from\Poster A2.png", "$from\Web banner.jpg", "$from\Products.jpg" "$work\Exports"
Copy-Item "$from\Cups.jpg", "$from\Cups retouch.psd", "$from\Shipping box.jpg" "$work\Clients\Dune Coffee"
Copy-Item "$from\Poster in frame.jpg" "$work\Clients\Harbour Books\Wall poster.jpg"
Set-Content "$work\Meeting notes.txt" "Thursday: packaging colours, second round.`nSend the poster proofs to print by Monday.`nAsk about the menu boards for the new shop."
Set-Content "$work\Fonts\Licences.txt" "Open licences for the brand's two typefaces."
$days = @{ "Brand guidelines.pdf" = 2; "Poster artwork.ai" = 21; "Packaging.psd" = 1; "Launch film.mp4" = 6; "Poster A2.png" = 1; "Poster in frame.jpg" = 3; "Products.jpg" = 9; "Web banner.jpg" = 12; "Cups.jpg" = 5; "Shipping box.jpg" = 34; "Exports for print.zip" = 0; "Meeting notes.txt" = 4; "Clients" = 40; "Brand" = 21; "Exports" = 0; "Fonts" = 58 }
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

# Behind everything: a quiet dark picture of soft lights, for the styles one sees through.
$back = New-Object Windows.Forms.Form; $back.FormBorderStyle = "None"; $back.StartPosition = "Manual"; $back.Bounds = $screen; $back.ShowInTaskbar = $false
$sky = New-Object Drawing.Bitmap $screen.Width, $screen.Height; $g = [Drawing.Graphics]::FromImage($sky); $g.Clear([Drawing.Color]::FromArgb(10, 12, 30))
foreach ($l in @(200, 250, 900, 40, 90, 255), @(1650, 120, 800, 170, 60, 255), @(1050, 1040, 950, 255, 70, 140), @(1880, 860, 700, 255, 170, 60), @(560, 820, 640, 20, 200, 220)) {
  $k = $screen.Width / 1920; $o = New-Object Drawing.Drawing2D.GraphicsPath; $o.AddEllipse([single](($l[0] - $l[2]) * $k), [single](($l[1] - $l[2]) * $k), [single](2 * $l[2] * $k), [single](2 * $l[2] * $k))
  $b = New-Object Drawing.Drawing2D.PathGradientBrush $o; $b.CenterColor = [Drawing.Color]::FromArgb(190, $l[3], $l[4], $l[5]); $b.SurroundColors = @([Drawing.Color]::FromArgb(0, $l[3], $l[4], $l[5])); $b.SetSigmaBellShape(1); $g.FillPath($b, $o)
}
$back.BackgroundImage = $sky; $back.Show(); $back.Activate(); [Windows.Forms.Application]::DoEvents()

foreach ($style in "Windows", "Mac", "Liquid Glass", "Aero", "Clear", "Linux", "Kashkool", "Frosted") {
  foreach ($dark in 1, 0) {
    $tag = "$($style.ToLower().Replace(' ', '-'))-$(if ($dark) { 'dark' } else { 'light' })"
    Open @("kit_style=$style", "kit_style_dark=$dark", "view=176`t0`t0`t0", "preview=1"); [Windows.Forms.Application]::DoEvents()
    Keys "products" 4000; Aside; Shot "$tag-icons"
    # The same with the settings open where the style is chosen.
    if ($dark) { Click 934 122 2500; Aside; Shot "$tag-settings"; Keys "{ESC}" 800 }
  }
}
# For the front page on GitHub: what Kept can do, in Liquid Glass.
$look = @("kit_style=Liquid Glass", "kit_style_dark=1")
Open ($look + "view=0`t0`t0`t0"); [Windows.Forms.Application]::DoEvents()
Keys "products" 2500; Aside; Shot "page-details"
Click 410 122 1200; Keys "{UP}{UP}{UP}{ENTER}" 2500; Keys "{HOME}" 800; Aside; Shot "page-groups"
Click 410 122 1200; Keys "{UP}{UP}{UP}{UP}{ENTER}" 1500
Keys "^f" 600; Keys "poster" 3500; Aside; Shot "page-search"; Keys "{ESC}" 1000
Click 85 576 2500; Aside; Shot "page-tags"; Keys "%{LEFT}" 1500
Keys "exports for" 1000; Keys "{ENTER}" 3000; Keys "print" 1000; Keys "{ENTER}" 2500; Keys "poster" 1500; Aside; Shot "page-zip"
Open ($look + "view=176`t0`t0`t0" + "preview=1"); [Windows.Forms.Application]::DoEvents()
Keys "products" 4000; Keys " " 3500; Aside; Shot "page-look"; Keys "{ESC}" 1500
Keys "brand g" 2500; Keys " " 5000; Aside; Shot "page-pdf"; Keys "{ESC}" 1500
Keys "^+8" 2500; Keys "products" 4000; Aside; Shot "page-gallery"
Open ($look + "view=176`t0`t0`t0" + "preview=1" + "language=ar"); [Windows.Forms.Application]::DoEvents(); Keys "products" 4000; Aside; Shot "page-arabic"
# Kept as the Save window of Notepad, with Notepad's own choices in it.
Open ($look + "view=0`t0`t0`t0" + "dialogs=1"); [Windows.Forms.Application]::DoEvents()
$np = Start-Process notepad -PassThru; Start-Sleep 4; $np.Refresh(); (New-Object -ComObject WScript.Shell).AppActivate($np.Id) | Out-Null; Start-Sleep 1
Keys "Opening on Thursday" 500; Keys "^s" 3000
# Kept comes forward for it in its own time.
foreach ($n in 1..25) { $h = [W]::GetForegroundWindow(); $t = New-Object Text.StringBuilder 300; [W]::GetWindowText($h, $t, 300) | Out-Null; if ("$t" -like "* - Kept") { break }; Start-Sleep 1 }
Start-Sleep 2; "for the Save window: $t"
[W]::MoveWindow($h, $left, $top, $wide, $tall, $true) | Out-Null; Start-Sleep 2; Keys "^a" 300; Keys "Opening invitation.txt" 800; Keys "^l" 800; Keys "c:\studio{ENTER}" 3000; Aside; Shot "page-save"
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
$other = "D:\Studio"; Remove-Item $other -Recurse -Force -ErrorAction SilentlyContinue; Copy-Item $work $other -Recurse; Get-ChildItem D:\ -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -ne "Studio" } | ForEach-Object { $_.Attributes = $_.Attributes -bor [IO.FileAttributes]::Hidden }
$work = $other
Open ($look + "view=-1`t0`t0`t0"); [Windows.Forms.Application]::DoEvents(); Keys "clients" 1500; Keys "{RIGHT}" 1500; Keys "{RIGHT}" 1500; Keys "cups" 2500; Aside; Shot "page-columns"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
"pictures done"
