# Takes the pictures for the front pages: a designer's folder, in four looks, each screen once. Publishes nothing.
param([string]$Exe = ".\Kept.exe")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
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
$from = "$PSScriptRoot\..\tests\portfolio"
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
function Round($tag, $look) {
  # The list with every detail.
  Open ($look + "view=0`t0`t0`t0")
  Keys "products" 2500; Aside; Shot "$tag-details"
  # Files of a kind together.
  Click 410 122 1200; Keys "{UP}{UP}{UP}{ENTER}" 2500; Keys "{HOME}" 800; Aside; Shot "$tag-groups"
  Click 410 122 1200; Keys "{UP}{UP}{UP}{UP}{ENTER}" 1500
  # What a search finds, and the files with a tag.
  Keys "^f" 600; Keys "poster" 3500; Aside; Shot "$tag-search"; Keys "{ESC}" 1000
  Click 85 576 2500; Aside; Shot "$tag-tags"; Keys "%{LEFT}" 1500
  # Inside a ZIP.
  Keys "exports for" 1000; Keys "{ENTER}" 3000; Keys "print" 1000; Keys "{ENTER}" 2500; Keys "poster" 1500; Aside; Shot "$tag-zip"
  # Large icons with the preview beside them, and the big look at a picture and at a PDF.
  Open ($look + "view=176`t0`t0`t0" + "preview=1")
  Keys "products" 4000; Aside; Shot "$tag-icons"
  Keys " " 3500; Aside; Shot "$tag-look"; Keys "{ESC}" 1500
  Keys "brand g" 2500; Keys " " 5000; Aside; Shot "$tag-look-pdf"; Keys "{ESC}" 1500
  # The page of looks in the settings.
  Click 934 122 3000; Aside; Shot "$tag-settings"; Keys "{ESC}" 1500
  # Two windows side by side.
  Keys "products" 1000; Keys "^+e" 4500; Aside; Shot "$tag-beside"; Keys "%{F4}" 1500
  # In Arabic.
  Open ($look + "view=176`t0`t0`t0" + "preview=1" + "language=ar")
  Keys "products" 4000; Aside; Shot "$tag-arabic"
}
Round "glass-dark" @("style=4", "dark=1", "back=3")
Round "clear-dark" @("style=4", "dark=1", "palette=7", "back=4")
Round "plain-dark" @("style=0", "dark=1")
Round "glass-light" @("style=4", "dark=0", "back=3")
# For the films: the Mac style, and the columns.
Open @("style=1", "dark=1", "view=176`t0`t0`t0", "preview=1"); Keys "products" 4000; Aside; Shot "mac-dark-icons"; Keys " " 3500; Aside; Shot "mac-dark-look"; Keys "{ESC}" 1500
Open @("style=1", "dark=0", "view=176`t0`t0`t0", "preview=1"); Keys "cups" 4000; Aside; Shot "mac-light-icons"
# The columns begin at the drive, so the folder stands on one with nothing else on it.
$other = "D:\Studio"; Remove-Item $other -Recurse -Force -ErrorAction SilentlyContinue; Copy-Item $work $other -Recurse; Get-ChildItem D:\ -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -ne "Studio" } | ForEach-Object { $_.Attributes = $_.Attributes -bor [IO.FileAttributes]::Hidden }
$work = $other
Open @("style=4", "dark=1", "palette=7", "back=4", "view=-1`t0`t0`t0"); Keys "clients" 1500; Keys "{RIGHT}" 1500; Keys "{RIGHT}" 1500; Keys "cups" 2500; Aside; Shot "clear-dark-columns"
Open @("style=4", "dark=1", "back=3", "view=-1`t0`t0`t0"); Keys "clients" 1500; Keys "{RIGHT}" 1500; Keys "{RIGHT}" 1500; Keys "cups" 2500; Aside; Shot "glass-dark-columns"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
"pictures done"
