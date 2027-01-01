# Starts the app on a real Windows desktop, uses it as a person would, and prints pictures of it into the log as text.
# Its three parts can run on machines of their own at the same time: "use", "looks" and "programs". Without a word: all.
param([string]$Exe = ".\Kept.exe", [string]$Part = "all")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, System.IO.Compression.FileSystem
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Text;
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, int[] r);
  public static int[] Place(IntPtr h) { var r = new int[4]; GetWindowRect(h, r); return r; }
  // Kept's windows that can be seen, the front one first.
  public static IntPtr[] Windows() { var all = new System.Collections.Generic.List<IntPtr>(); IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, "KeptWindow", null)) != IntPtr.Zero) if (IsWindowVisible(h)) all.Add(h); return all.ToArray(); }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  public static string Title(IntPtr h) { var s = new StringBuilder(300); GetWindowText(h, s, 300); return s.ToString(); }
  // Pulls the left edge of a window there and back, one size for each frame of a 60 Hz screen, as Dockt does between two windows. Gives back how long each size took.
  public static System.Threading.Tasks.Task<double[]> Pull(IntPtr h, int right, int tall, int from, int to, int steps) {
    return System.Threading.Tasks.Task.Run(() => {
      var took = new double[steps * 2]; var all = System.Diagnostics.Stopwatch.StartNew(); var one = new System.Diagnostics.Stopwatch();
      for (int i = 0; i < steps * 2; i++) {
        double p = i < steps ? i / (double)steps : 2 - i / (double)steps; p = p * p * (3 - 2 * p);
        int w = (int)(from + (to - from) * p);
        one.Restart(); MoveWindow(h, right - w, 0, w, tall, true); took[i] = one.Elapsed.TotalMilliseconds;
        while (all.Elapsed.TotalMilliseconds < (i + 1) * 16.667) System.Threading.Thread.Sleep(1);
      }
      return took; });
  }
  // Puts away what other programs have on this screen (Windows' own notes to a new machine too), so that only the desktop is left.
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int how);
  public static void Bare() { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, null, null)) != IntPtr.Zero) { var s = new StringBuilder(99); GetClassName(h, s, 99); var c = s.ToString(); if (IsWindowVisible(h) && Title(h) != "" && !c.StartsWith("Kept") && c != "Progman" && c != "WorkerW" && c != "Shell_TrayWnd") ShowWindowAsync(h, 0); } }
  // How many levels of Kept's own menu can be seen. It keeps a few of its windows ready, unseen.
  public static int Menus() { int n = 0; IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, "KeptMenu", null)) != IntPtr.Zero) if (IsWindowVisible(h)) n++; return n; }
}
"@
[W]::SetProcessDPIAware() | Out-Null
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Shot($name) {
  $b = New-Object Drawing.Bitmap 1024, 720
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
  "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
# Several pictures one right after the other, to see a movement frame by frame. Half size, to keep the log short.
function Burst($name, $count) {
  $all = @(); $watch = [Diagnostics.Stopwatch]::StartNew()
  foreach ($i in 1..$count) { $b = New-Object Drawing.Bitmap 1024, 720; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $all += ,@($b, $watch.ElapsedMilliseconds) }
  $i = 0
  foreach ($one in $all) { $i++; $small = New-Object Drawing.Bitmap $one[0], 512, 360; $m = New-Object IO.MemoryStream; $small.Save($m, [Drawing.Imaging.ImageFormat]::Jpeg); "SHOT $name-$i-at$($one[1])ms " + [Convert]::ToBase64String($m.ToArray()) }
}
# GitHub's machine has "Animation effects" turned off. A person's PC has them on, and so do these checks.
Add-Type -Namespace K -Name Anim -MemberDefinition '[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr value, uint flags);'
[K.Anim]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
[K.Anim]::SystemParametersInfo(0x25, 1, [IntPtr]::Zero, 3) | Out-Null # windows show what is in them while they are dragged
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Click($x, $y, $wait = 500) { [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 80; [W]::mouse_event(2,0,0,0,0); [W]::mouse_event(4,0,0,0,0); Start-Sleep -Milliseconds $wait }
function DragTo($x, $y, $tx, $ty) {
  [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 200; [W]::mouse_event(2,0,0,0,0); Start-Sleep -Milliseconds 200
  foreach ($i in 1..20) { [W]::SetCursorPos($x + ($tx - $x) * $i / 20, $y + ($ty - $y) * $i / 20) | Out-Null; [W]::mouse_event(1,1,0,0,0); Start-Sleep -Milliseconds 40 }
  # The first drag takes Windows a moment to start. Rest on the spot, as a hand does, so that it has caught up before the button goes up.
  Start-Sleep -Milliseconds 600; [W]::SetCursorPos($tx, $ty) | Out-Null; [W]::mouse_event(1,0,1,0,0); Start-Sleep -Milliseconds 300
}
# What part of the screen differs between two pictures, in percent.
function Screen { $b = New-Object Drawing.Bitmap 1024, 720; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b }
function Differs($a, $b, $l, $t, $r, $d) { $n = 0; $all = 0; for ($y = $t; $y -lt $d; $y += 3) { for ($x = $l; $x -lt $r; $x += 3) { $all++; $p = $a.GetPixel($x, $y); $q = $b.GetPixel($x, $y); if ([Math]::Abs($p.R - $q.R) + [Math]::Abs($p.G - $q.G) + [Math]::Abs($p.B - $q.B) -gt 30) { $n++ } } }; [Math]::Round(100 * $n / $all, 2) }
function LetGo($wait = 2000) { [W]::mouse_event(4,0,0,0,0); Start-Sleep -Milliseconds $wait }
function RightClick($x, $y, $wait = 1500) { [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 80; [W]::mouse_event(8,0,0,0,0); [W]::mouse_event(16,0,0,0,0); Start-Sleep -Milliseconds $wait }

$work = "C:\Work"
New-Item -ItemType Directory -Force "$work\Clients\Logo", "$work\Exports", "$work\$([string][char]0x0635+[char]0x0648+[char]0x0631)" | Out-Null
$i = 0
foreach ($c in "217,119,87", "0,95,184", "80,160,90", "160,80,200") {
  $i++; $rgb = $c.Split(","); $w = @(1600, 800, 1000, 1920)[$i - 1]; $h = @(900, 1200, 1000, 1080)[$i - 1]
  $b = New-Object Drawing.Bitmap $w, $h; $g = [Drawing.Graphics]::FromImage($b)
  $g.Clear([Drawing.Color]::FromArgb($rgb[0], $rgb[1], $rgb[2])); $g.FillEllipse([Drawing.Brushes]::White, $w / 4, $h / 4, $w / 2, $h / 2)
  $b.Save("$work\Poster $i.png")
}
foreach ($n in "Brief.pdf", "notes.txt", "Invoice 2.docx", "Invoice 10.docx", "A very long file name that does not fit in a single line of the grid.psd", ([string][char]0x0634 + [char]0x0639 + [char]0x0627 + [char]0x0631 + ".ai")) { Set-Content "$work\$n" ("x" * (Get-Random -Maximum 90000)) }
Set-Content "$work\Clients\Logo\poster draft.txt" "draft"

"Windows " + [Environment]::OSVersion.Version
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize AppsUseLightTheme 1 -ErrorAction SilentlyContinue
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced IconsOnly 0 -ErrorAction SilentlyContinue
$p = Start-Process $Exe "`"$work`"" -PassThru
Start-Sleep 5
$p.Refresh(); $h = $p.MainWindowHandle
Check ($h -ne 0) "the window opens"
[W]::MoveWindow($h, 10, 10, 1000, 690, $true) | Out-Null; [W]::SetForegroundWindow($h) | Out-Null; Start-Sleep 2
Check ($p.MainWindowTitle -eq "Work - Kept") "it shows the folder: $($p.MainWindowTitle)"
function MenuUp { for ($i = 0; $i -lt 60; $i++) { if ([W]::Menus() -gt 0) { Start-Sleep -Milliseconds 400; return $true }; Start-Sleep -Milliseconds 300 }; $false }
$set = "$env:LOCALAPPDATA\Kept\settings.txt"
if ($Part -in "all", "use") {
Shot "details"
# Other programs can ask what the window is made of: a screen reader, or Snipt when it captures one panel.
& pwsh -NoProfile -File "$PSScriptRoot\describe.ps1" ([long]$h) | ForEach-Object { $_; if ($_ -like "FAILED*") { $fails++ } }
# A key that means nothing: how long the first one takes by itself, and how long Kept takes to answer after it.
$watch = [Diagnostics.Stopwatch]::StartNew(); Keys "{F15}" 0; "the first key took $($watch.ElapsedMilliseconds) ms"
DragTo 300 421 300 197; Shot "drag"; LetGo
# A move writes the file at its new place first and takes the old one away after: wait for both.
foreach ($n in 1..30) { if ((Test-Path "$work\Clients\notes.txt") -and -not (Test-Path "$work\notes.txt")) { break }; Start-Sleep -Milliseconds 500 }
Check ((Test-Path "$work\Clients\notes.txt") -and -not (Test-Path "$work\notes.txt")) "dragging a file into a folder moves it (there: $(Test-Path "$work\Clients\notes.txt"), still here: $(Test-Path "$work\notes.txt"))"
$watch = [Diagnostics.Stopwatch]::StartNew(); Keys "^z" 2000; $took = $watch.ElapsedMilliseconds; $hung = [W]::IsHungAppWindow($h); Check (Test-Path "$work\notes.txt") "Ctrl+Z takes the move back ($took ms, window hangs: $hung)"
# On the Recycle Bin at the side it is deleted. Where that line stands depends on how many disks the PC has.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$bin = [Windows.Automation.AutomationElement]::FromHandle($h).FindFirst([Windows.Automation.TreeScope]::Descendants, (New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), "Recycle Bin"))
$by = if ($bin) { [int]($bin.Current.BoundingRectangle.Y + $bin.Current.BoundingRectangle.Height / 2) } else { 503 }
DragTo 300 421 100 $by; Shot "drag-bin"; LetGo 2500; Check (-not (Test-Path "$work\notes.txt")) "let go on the Recycle Bin a file is deleted (line at $by)"
Keys "^z" 2500; Check (Test-Path "$work\notes.txt") "and Ctrl+Z brings it back"
DragTo 560 620 300 440; Shot "marquee"; LetGo 300

Keys "poster 1"; Keys "{F2}"; Shot "rename"
Keys "Cover"; Keys "{ENTER}" 1500
Check (Test-Path "$work\Cover.png") "F2 renames and keeps the extension"
Keys "^z" 1500; Check (Test-Path "$work\Poster 1.png") "Ctrl+Z takes the rename back"
Keys "{DELETE}" 2500; Check (-not (Test-Path "$work\Poster 1.png")) "Delete"
Shot "deleted"
# The Recycle Bin opens in Kept: the deleted file is listed there and comes back from there.
Click 97 503 2500; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Recycle Bin - Kept") "the Recycle Bin opens in Kept: $($p.MainWindowTitle)"
Keys "^f" 500; Keys "poster" 1500; Shot "bin-search"; Keys "{ESC}" 1500; Keys "poster 1" 800; Shot "bin"; Click 80 122 2500; Check (Test-Path "$work\Poster 1.png") "Restore brings a file back from the Recycle Bin"
Check (@(Get-Process explorer | Where-Object { $_.MainWindowTitle -like "Recycle*" }).Count -eq 0) "and no window of File Explorer opened for it"
Keys "%{LEFT}" 2000; $p.Refresh(); Check ($p.MainWindowTitle -eq "Work - Kept") "back from the Recycle Bin: $($p.MainWindowTitle)"
Click 97 535 4000; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Network - Kept") "the network opens in Kept: $($p.MainWindowTitle)"; Shot "network"; Keys "%{LEFT}" 2000; Keys "%{LEFT}" 2000
# The first right-click on a file loads what other programs add. The menu comes at once, and the window never hangs.
$watch = [Diagnostics.Stopwatch]::StartNew(); [W]::SetCursorPos(300, 421) | Out-Null; Start-Sleep -Milliseconds 80; [W]::mouse_event(8,0,0,0,0); [W]::mouse_event(16,0,0,0,0); $watch.Restart()
while ([W]::Menus() -eq 0 -and $watch.ElapsedMilliseconds -lt 15000) { Start-Sleep -Milliseconds 10 }; $came = $watch.ElapsedMilliseconds; Shot "first-menu"
$hung = $false; foreach ($n in 1..80) { if ([W]::IsHungAppWindow($h)) { $hung = $true }; Start-Sleep -Milliseconds 100 }
Check ($came -lt 1500) "the first right-click on a file shows a menu at once ($came ms)"; Check (-not $hung) "and Kept never stops answering"; Shot "first-menu-full"
Keys "{ESC}" 600; Check ([W]::Menus() -eq 0) "Esc closes it"
RightClick 300 421 1200; Check ([W]::Menus() -eq 1) "it opens again"; Click 700 640 600; Check ([W]::Menus() -eq 0) "a click beside it closes it"
# A place is taken out of the sidebar by its menu.
RightClick 97 341 300; Check (MenuUp) "a right-click on a place of the sidebar opens its menu"; Shot "place-menu"
# Its last line leads on to everything Windows and other programs offer for the folder.
Keys "{UP}{ENTER}" 2500; Check (MenuUp) "More options opens the full menu of Windows for the place"; Shot "place-more"; Keys "{ESC}" 500; Keys "{ESC}" 500
RightClick 97 341 300; Check (MenuUp) "and the short menu opens again"
Keys "{DOWN}{DOWN}{DOWN}{ENTER}" 1500; Shot "place-gone"
Check (@(Get-Content $set | Where-Object { $_ -like "hide=*Music*" }).Count -eq 1) "Remove from sidebar takes the place out, and it is remembered"
RightClick 97 164 300; Check (MenuUp) "This PC then offers to restore the sidebar"; Shot "place-restore"
Keys "{DOWN}{ENTER}" 1500; Shot "place-back"
Check (@(Get-Content $set | Where-Object { $_ -like "hide=*" }).Count -eq 0) "Restore the sidebar brings every place back"
Keys "poster 1" 800; Keys "{DELETE}" 2500
Keys "^z" 2000; Check (Test-Path "$work\Poster 1.png") "Ctrl+Z brings it back"
Keys "^y" 2500; Check (-not (Test-Path "$work\Poster 1.png")) "Ctrl+Y does again what was taken back"; Keys "^z" 2500; Check (Test-Path "$work\Poster 1.png") "and Ctrl+Z takes that back too"
# Files of a kind stand together under a title, chosen in Sort.
Click 410 122 1000; Shot "sort-menu"; Keys "{UP}{UP}{UP}{ENTER}" 2000; Shot "groups"
Check (@(Get-Content $set | Where-Object { $_ -match '^folder=.*work\t-?\d+\t\d\t\d\t1$' }).Count -eq 1) "Group by type is chosen in Sort and remembered for the folder"
Keys "{HOME}" 500; Keys "{DOWN}" 500; Keys "{DOWN}" 500; Keys "{DOWN}" 500; Keys "{DOWN}" 500; Keys "{DOWN}" 800; Shot "groups-keys"
Click 410 122 1000; Keys "{UP}{UP}{UP}{UP}{ENTER}" 2000
Check (@(Get-Content $set | Where-Object { $_ -match '^folder=.*work\t-?\d+\t\d\t\d\t1$' }).Count -eq 0) "No groups puts the files back in one list"
# Every line of View does what it says, and nothing else: Small icons and List once changed the language.
$spoke = @(Get-Content $set | Where-Object { $_ -like "language=*" }) -join ""
Click 500 122 1000; Shot "view-menu"; Keys "{DOWN}{DOWN}{DOWN}{DOWN}{ENTER}" 2000; Shot "view-small"
Check (@(Get-Content $set | Where-Object { $_ -match '^folder=.*work\t-3\t' }).Count -eq 1) "Small icons is chosen in View"
Click 500 122 1000; Keys "{DOWN}{DOWN}{DOWN}{DOWN}{DOWN}{ENTER}" 2000; Shot "view-list"
Check (@(Get-Content $set | Where-Object { $_ -match '^folder=.*work\t-4\t' }).Count -eq 1) "List is chosen in View"
Check ((@(Get-Content $set | Where-Object { $_ -like "language=*" }) -join "") -eq $spoke) "and the language stays as it was"
Keys "^+6" 1500
# With the settings open, the keys are not for the files behind them.
Keys "poster 1" 1000; Keys "^," 1500; Keys "{DELETE}" 2000; Shot "settings-delete"; Check (Test-Path "$work\Poster 1.png") "Delete with the settings open deletes no file"; Keys "{ESC}" 20 # typing goes on at once, while the settings still slide away
Keys "poster 1"; Keys "+{DOWN}+{DOWN}+{DOWN}"; Keys "{F2}"; Keys "Shot ##"; Shot "rename-many"; Keys "{ENTER}" 2500
Check ((Test-Path "$work\Shot 01.png") -and (Test-Path "$work\Shot 04.png") -and -not (Test-Path "$work\Poster 2.png")) "a pattern renames many files at once"
Keys "^z" 2500; Check ((Test-Path "$work\Poster 1.png") -and (Test-Path "$work\Poster 4.png")) "Ctrl+Z takes all the names back"
Keys "^+n" 2000; Keys "Fresh{ENTER}" 1500; Check (Test-Path "$work\Fresh") "a new folder gets the name typed"
Keys "notes"; Keys "^c" 1500; Keys "Fresh" 1200; Keys "{ENTER}" 1200
$p.Refresh(); Check ($p.MainWindowTitle -eq "Fresh - Kept") "Enter opens the folder: $($p.MainWindowTitle)"
Keys "^v" 2000; Check (Test-Path "$work\Fresh\notes.txt") "copy and paste"
Keys "%{UP}" 1200; $p.Refresh(); Check ($p.MainWindowTitle -eq "Work - Kept") "Alt+Up"
Keys "^+2" 3000; Keys "poster 2" 1200; Keys "%p" 2500; Shot "icons"; Keys "{HOME}" 1500; Shot "icons-top"; Keys "brief" 1500; Shot "icons-pdf"; Keys "poster 2" 1200
Keys " " 0; Burst "look-in" 8; Start-Sleep 2; Shot "look"; Keys "{ESC}" 0; Burst "look-out" 6; Start-Sleep 1
Keys "%p"; Keys "^+6"
Keys "clients" 800; Keys "{ENTER}" 2000; Keys "^+7" 2000; Shot "columns"; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Clients - Kept") "column view: $($p.MainWindowTitle)"
Keys "{LEFT}" 2000; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Work - Kept") "the left arrow goes up in column view: $($p.MainWindowTitle)"; Shot "columns-up"
Keys "^+6" 800
# Real files of the kinds designers keep (made by tools/samples.py): a report of four pages, tall and wide, with
# Arabic in it, the same behind a password, one cut off, an Illustrator file and a Photoshop file.
New-Item -ItemType Directory C:\Real -Force | Out-Null; Copy-Item "$PSScriptRoot\..\tests\samples\*" C:\Real
Keys "^l"; Keys "c:\real{ENTER}" 2500; Shot "real-list"; Keys "^+2" 5000; Shot "real-icons"
Keys "report" 1500; Keys " " 3500; Shot "real-look-pdf"; Keys "{DOWN}" 2500; Shot "real-look-pdf-wide"; Keys "{ESC}" 1500
Keys "logo" 1500; Keys " " 3500; Shot "real-look-ai"; Keys "{ESC}" 1500
Keys "cover" 1500; Keys " " 3500; Shot "real-look-psd"; Keys "{ESC}" 1500
Keys "poster" 1500; Keys " " 3500; Shot "real-look-psd-tall"; Keys "{ESC}" 1500
Keys "locked" 1500; Keys " " 3500; Shot "real-look-locked"; Keys "wrong{ENTER}" 3000; Shot "real-look-wrong"; Click 475 431 500; Keys "kept" 300; Shot "real-look-typing"; Keys "{ENTER}" 3500; Shot "real-look-unlocked"; Keys "{ESC}" 1500
# A Word file, made here from the one page that matters.
$doc = "C:\Real\made\word"; New-Item -ItemType Directory -Force $doc | Out-Null
[IO.File]::WriteAllText("$doc\document.xml", '<w:document><w:body><w:p><w:r><w:t>An offer for the new shop</w:t></w:r></w:p><w:p/><w:p><w:r><w:t>Three signs, two windows and a menu, ready in four weeks.</w:t></w:r></w:p></w:body></w:document>')
[IO.Compression.ZipFile]::CreateFromDirectory("C:\Real\made", "C:\Real\offer.docx"); Start-Sleep 2
Keys "offer" 1500; Keys " " 3000; Shot "real-look-word"; Keys "{ESC}" 1500
Keys "torn" 1500; Keys " " 3500; Shot "real-look-torn"; Keys "{ESC}" 1500
# What Windows has a part for is drawn by that part. Without Office on this machine a letter in RTF shows the way.
[IO.File]::WriteAllText("C:\Real\zz letter.rtf", '{\rtf1\ansi{\fonttbl{\f0 Georgia;}}{\colortbl;\red180\green80\blue20;}\f0\fs56\cf1 DUNE coffee\par\fs28\cf0 An offer for the \b new shop\b0 , ready in \i four weeks\i0 .\par}'); Start-Sleep 2; Remove-Item "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue
Keys "zz l" 1500; Keys " " 6000; Shot "layout-look"; Keys "{ESC}" 1500; Shot "layout-gone"; "the parts of Windows said: " + ((Get-Content "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue) -join " | ")
# The gallery: one large, all in a strip below, and the arrow keys go along it.
Keys "{HOME}" 500; Keys "^+8" 3500; Shot "gallery"; Keys "{RIGHT}" 3000; Shot "gallery-next"; Keys "{END}" 5000; Shot "gallery-end"
Check (@(Get-Content $set | Where-Object { $_ -match '^folder=.*real\t-2\t' }).Count -eq 1) "the gallery is remembered for the folder"
Keys "^+6" 1500; Keys "%{LEFT}" 2500; $p.Refresh(); Check ($p.MainWindowTitle -eq "Work - Kept") "back from the real files: $($p.MainWindowTitle)"
# Numbered files: a search counts them as the folder does, 1, 2, 3 and not 1, 10, 11. The views of names with small signs,
# the message at a name that cannot be, and what the large look says of a file and of a folder.
New-Item -ItemType Directory -Force c:\counts, c:\counts\Sketches | Out-Null; foreach ($i in 1..90) { [IO.File]::WriteAllText("c:\counts\Frame $i.txt", "x" * $i) }; foreach ($i in 1..3) { [IO.File]::WriteAllText("c:\counts\Sketches\part $i.txt", "words") }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$isFile = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::ListItem)
function Names($like) { @([Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle).FindAll([Windows.Automation.TreeScope]::Descendants, $isFile) | ForEach-Object { $_.Current.Name } | Where-Object { $_ -like $like }) }
Keys "^l"; Keys "c:\counts{ENTER}" 2500; Keys "^f"; Keys "frame" 2500; Shot "counts-search"; $n = Names "Frame*"
Check (($n[0..11] -join ",") -eq ((1..12 | ForEach-Object { "Frame $_.txt" }) -join ",")) "a search counts as the folder does: $($n[0..11] -join ', ')"; Keys "{ESC}" 1000
# More than the first sixty that come at once, in a folder below: 7, 8 and 9 stand before 10 there too.
New-Item -ItemType Directory -Force c:\counts\Cups | Out-Null; foreach ($i in 1..600) { [IO.File]::WriteAllText("c:\counts\Cups\Dune cup $i.txt", "x" * ($i % 13)) }; Start-Sleep 2
Keys "^f"; Keys "dune cup" 3000; Shot "counts-many"; $n = @(Names "Dune cup*"); $last = [Math]::Min($n.Count, 18) - 1
Check ($last -ge 9 -and ($n[0..$last] -join ",") -eq ((1..($last + 1) | ForEach-Object { "Dune cup $_.txt" }) -join ",")) "and it does so with 600 files in a folder below: $($n[0..$last] -join ', ')"; Keys "{ESC}" 1000
Remove-Item -Recurse -Force c:\counts\Cups; Start-Sleep 1
Keys "^+4" 1500; Shot "view-small"; $n = Names "Frame*"; Check ($n.Count -gt 40) "small icons stand in several columns ($($n.Count) in sight)"
Keys "^+5" 1500; Shot "view-list"; $n = Names "Frame*"; Check ($n.Count -gt 30) "the list goes down and then across ($($n.Count) in sight)"
Keys "{HOME}{DOWN}{DOWN}" 500; Keys "{RIGHT}" 800; Shot "view-list-right"; Keys "{END}" 1500; Shot "view-list-end"; Check (@(Names "Frame 90*").Count -eq 1) "the End key goes to the last column"
DragTo 760 640 420 330; Shot "view-list-marquee"; LetGo 300
Keys "{HOME}{DOWN}{DOWN}" 800; Keys "{F2}" 500; Keys "Take"; Keys "?" 500; Shot "name-bad"; Keys " one" 500; Shot "name-good"; Keys "{ENTER}" 1500; Check (Test-Path "c:\counts\Take one.txt") "a letter that no name can have is left out"
Keys "^+6" 1000; Keys "sketches" 1200; Keys " " 2500; Shot "look-folder"; Keys "{ESC}" 1200; Keys "frame 1" 1200; Keys " " 2000; Shot "look-one-byte"; Keys "{ESC}" 1200
RightClick 400 197 3000; Shot "menu-folder"; Keys "{ESC}" 500; Keys "{ESC}" 500; Keys "sketches" 1200; Keys "{ENTER}" 2000; RightClick 500 520 3000; Shot "menu-empty"; Keys "{ESC}" 500; Keys "{ESC}" 500; Keys "%{LEFT}" 1500
Click 410 122 800; Shot "menu-sort-or-view"; Keys "{ESC}" 500
Keys "%{LEFT}" 2500; $p.Refresh(); Check ($p.MainWindowTitle -eq "Work - Kept") "back from the numbered files: $($p.MainWindowTitle)"
# The Tab key goes through the parts of the window with a ring, and in the settings it reaches every switch.
Keys "poster 1" 1000; function Focused { $f = [Windows.Automation.AutomationElement]::FocusedElement.Current; "$($f.Name) ($($f.ControlType.ProgrammaticName -replace 'ControlType.'))" }
$told = foreach ($i in 1..8) { Keys "{TAB}" 500; Focused; Shot "tab-$i" }; $said = @($told | Where-Object { $_ -notlike "SHOT*" }); $told | Where-Object { $_ -like "SHOT*" }; Keys "{TAB}" 500
Check (@($said | Select-Object -Unique).Count -ge 6 -and @($said | Where-Object { $_ -match "^ ?\(|Kept \(" }).Count -eq 0) "a screen reader hears where the ring stands: $($said -join ' | ')"
foreach ($i in 1..2) { Keys "+{TAB}" 300 }; Keys "{DOWN}{DOWN}" 500; Shot "tab-place"; Keys "{ENTER}" 2500; $p.Refresh(); $where = $p.MainWindowTitle; Keys "%{LEFT}" 2000; Check ($where -notlike "Work*") "Tab and the arrows reach a folder at the side, and Enter opens it ($where)"
Keys "{ESC}" 500; Keys "poster 1" 1000; Keys "^," 1500; Keys "{TAB}" 500; Shot "tab-pages"; Keys "{RIGHT}" 300; Keys " " 1200; Keys "{TAB}" 500; Shot "tab-switch"
$was = @(Get-Content $set | Where-Object { $_ -like "hidden=*" }); Keys " " 1200; $now = @(Get-Content $set | Where-Object { $_ -like "hidden=*" }); Keys " " 1200; $then = @(Get-Content $set | Where-Object { $_ -like "hidden=*" })
Check ("$was" -ne "$now" -and "$then" -eq "$was") "Tab, the arrows and the space reach a switch in the settings ($was, $now, $then)"
Keys "+{TAB}" 300; Keys "{HOME}" 300; Keys " " 1000; Keys "{TAB}" 400; "        on the page of styles: $(Focused)"; Shot "tab-styles"; Keys "{DOWN}" 400; Shot "tab-styles-down"; foreach ($i in 1..4) { Keys "{TAB}" 500 }; Shot "tab-wheel"; foreach ($i in 1..4) { Keys "{TAB}" 500 }; Shot "tab-far"; Keys "{ESC}" 1500
Keys "^f"; Keys "poster" 2000; Shot "search"; Keys "{ESC}" 800
Keys "^t" 2000; Shot "pc"
Keys "^l"; Keys "c:\windows{ENTER}" 2500; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Windows - Kept") "an address can be typed: $($p.MainWindowTitle)"
Shot "windows"
New-Item -ItemType Directory C:\Packed\Logos\final -Force | Out-Null; "brief" | Set-Content C:\Packed\Logos\brief.txt; "a" * 5000 | Set-Content C:\Packed\Logos\final\mark.svg
Compress-Archive -Path C:\Packed\Logos -DestinationPath C:\Packed\Logos.zip -Force
Keys "^l"; Keys "c:\packed{ENTER}" 2000; Keys "logos.zip" 800; Keys "{ENTER}" 2000; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Logos.zip - Kept") "a ZIP opens like a folder: $($p.MainWindowTitle)"
Keys "logos" 800; Keys "{ENTER}" 2000; Shot "zip"; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Logos - Kept") "a folder in the ZIP opens: $($p.MainWindowTitle)"
Keys "brief" 800; Keys "^c" 3000; Check (@(Get-ChildItem "$env:TEMP\Kept\*\brief.txt" -ErrorAction SilentlyContinue).Count -eq 1) "a file is copied out of the ZIP"; Shot "zip-copied"
Keys "{DELETE}" 1000; Check ((Get-Process Kept).Count -ge 1 -and (Test-Path C:\Packed\Logos.zip)) "nothing in a ZIP can be deleted"
Keys "^f" 500; Keys "mark" 2000; Shot "zip-search"; Keys "{DOWN}" 500; Keys "^c" 3000; Check (@(Get-ChildItem "$env:TEMP\Kept\*\mark.svg" -ErrorAction SilentlyContinue).Count -eq 1) "a search in a ZIP finds what lies deeper in it"; Keys "^f" 300; Keys "{ESC}" 1000
# A RAR opens like a folder too. The tests write a small one with Arabic names.
& (Join-Path (Split-Path $Exe) "tests.exe") rar C:\Packed\Arabic.rar | Out-Null
Keys "^l"; Keys "c:\packed{ENTER}" 2000; Keys "arabic.rar" 800; Keys "{ENTER}" 2500; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Arabic.rar - Kept") "a RAR opens like a folder: $($p.MainWindowTitle)"
Keys "{HOME}" 500; Keys "{ENTER}" 2000; Shot "rar"; Keys "{HOME}" 500; Keys "^c" 3000; Check (@(Get-ChildItem "$env:TEMP\Kept\*\*.txt" -ErrorAction SilentlyContinue | Where-Object { $_.Length -eq 35 }).Count -eq 1) "a file with an Arabic name is copied out of the RAR"
# Archives with a password. One shows its names and asks when a file is wanted, the other asks first.
New-Item -ItemType Directory C:\Locked -Force | Out-Null; Copy-Item "$PSScriptRoot\..\tests\locked\*" C:\Locked; Get-ChildItem "$env:TEMP\Kept\*\menu.txt" -ErrorAction SilentlyContinue | Remove-Item
Keys "^l"; Keys "c:\locked{ENTER}" 2000; Keys "data.rar" 800; Keys "{ENTER}" 2000; Keys "{HOME}" 500; Keys "{ENTER}" 2000; Keys "menu" 800; Keys "^c" 2500; Shot "locked-asks"
Keys "wrong{ENTER}" 2500; Shot "locked-wrong"; Check (@(Get-ChildItem "$env:TEMP\Kept\*\menu.txt" -ErrorAction SilentlyContinue).Count -eq 0) "nothing comes out with a wrong password"
Keys "dune26{ENTER}" 3000; Shot "locked-open"; Check (@(Get-ChildItem "$env:TEMP\Kept\*\menu.txt" -ErrorAction SilentlyContinue).Count -eq 1) "the right password brings the file out of the locked RAR"
Keys "^l"; Keys "c:\locked{ENTER}" 2000; Keys "names.7z" 800; Keys "{ENTER}" 2500; Shot "locked-names"; Keys "{ESC}" 1000; Shot "locked-closed"
Keys "^l"; Keys "c:\locked{ENTER}" 2000; Keys "names.7z" 800; Keys "{ENTER}" 2500; Keys "كلمة1{ENTER}" 3500; Shot "locked-names-open"
# A server opens like a folder. The small server of the tests plays it.
$server = Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "ftp 2121" -PassThru -WindowStyle Hidden; Start-Sleep 2
Keys "^l"; Keys "ftp://me:secret@127.0.0.1:2121/{ENTER}" 3000; Shot "ftp"; $p.Refresh(); Check ($p.MainWindowTitle -ceq "ftp://me@127.0.0.1:2121 - Kept") "a server opens like a folder, and the password is not kept in the address: $($p.MainWindowTitle)"
Keys "{HOME}" 500; Keys "{ENTER}" 3000; Shot "ftp-inside"; $p.Refresh(); Check ($p.MainWindowTitle -like "?????? - Kept") "a folder on the server opens: $($p.MainWindowTitle)"
Keys "%{UP}" 2500; Keys "read" 800; Keys "^c" 3500; Check (@(Get-ChildItem "$env:TEMP\Kept\*\read me.txt" -ErrorAction SilentlyContinue).Count -eq 1) "a file is copied from the server"
Keys "^l"; Keys "ftp://me@127.0.0.1:2121{ENTER}" 2500; Keys "^+n" 3000; Shot "ftp-new"; Keys "Sent{ENTER}" 3000; [Windows.Forms.Clipboard]::Clear()
$files = New-Object Collections.Specialized.StringCollection; $files.Add("$work\notes.txt") | Out-Null; [Windows.Forms.Clipboard]::SetFileDropList($files); Keys "^v" 3500; Shot "ftp-sent"
RightClick 500 560 900; Shot "ftp-menu"; Keys "{ESC}" 500
Keys "^l"; Keys "ftp://nobody@127.0.0.1:2121/{ENTER}" 3000; Shot "ftp-refused"
$server | Stop-Process -Force -ErrorAction SilentlyContinue
"F9 = Open: C:\Work\Exports", "Alt+1 = Go up", "F8 = Send to phone" | Set-Content "$env:LOCALAPPDATA\Kept\keys.txt"; Start-Sleep 2
Keys "{F9}" 2000; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Exports - Kept") "a shortcut of one's own opens a folder: $($p.MainWindowTitle)"
Keys "%1" 2000; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Work - Kept") "a shortcut of one's own goes up: $($p.MainWindowTitle)"
Keys "poster 1" 800; Keys "{F8}" 2500; Shot "phone"; Keys "{ESC}" 800; Keys "{F9}" 1500; $p.Refresh(); Check ($p.MainWindowTitle -ceq "Exports - Kept") "the card for a phone closes with Esc: $($p.MainWindowTitle)"; Keys "%1" 1500
Remove-Item "$env:LOCALAPPDATA\Kept\keys.txt"; Start-Sleep 2
Keys "^w" 800
RightClick 500 600; Shot "menu"; Keys "{ESC}" 500; Keys "{ESC}" 500
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize AppsUseLightTheme 0
Keys "^+e" 3500; $all = New-Object Drawing.Bitmap 1024, 768; $gg = [Drawing.Graphics]::FromImage($all); $gg.CopyFromScreen(0, 0, 0, 0, $all.Size)
$mm = New-Object IO.MemoryStream; $all.Save($mm, [Drawing.Imaging.ImageFormat]::Png); "SHOT beside " + [Convert]::ToBase64String($mm.ToArray())
Keys "%{F4}" 1500; [W]::MoveWindow($h, 10, 10, 1000, 690, $true) | Out-Null; [W]::SetForegroundWindow($h) | Out-Null; Start-Sleep 1
$p.CloseMainWindow() | Out-Null; Start-Sleep 2
Check $p.HasExited "it closes"
$p = Start-Process $Exe -PassThru; Start-Sleep 4; $p.Refresh(); [W]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Check ($p.MainWindowTitle -eq "Work - Kept") "the tabs come back: $($p.MainWindowTitle)"
Keys "%p" 800; Keys "poster 3" 2500; Shot "dark"
"memory " + [int]((Get-Process -Id $p.Id).WorkingSet64 / 1MB) + " MB, private " + [int]((Get-Process -Id $p.Id).PrivateMemorySize64 / 1MB) + " MB"
Keys "{ESC}"; Keys "poster 3" 800; Click 575 122 1200; Shot "tools"; Keys "{ESC}" 500
# Previews: only the file shows, a text file shows its first lines, and a sound plays in place.
$ms = New-Object IO.MemoryStream; $bw = New-Object IO.BinaryWriter $ms; $sr = 8000; $n = $sr * 6
$bw.Write([Text.Encoding]::ASCII.GetBytes("RIFF")); $bw.Write([int](36 + $n)); $bw.Write([Text.Encoding]::ASCII.GetBytes("WAVEfmt ")); $bw.Write([int]16); $bw.Write([int16]1); $bw.Write([int16]1); $bw.Write([int]$sr); $bw.Write([int]$sr); $bw.Write([int16]1); $bw.Write([int16]8)
$bw.Write([Text.Encoding]::ASCII.GetBytes("data")); $bw.Write([int]$n); foreach ($i in 0..($n - 1)) { $bw.Write([byte](128 + 20 * [Math]::Sin($i / 3.0))) }; [IO.File]::WriteAllBytes("$work\zz tone.wav", $ms.ToArray())
# A real PDF of three pages, written by hand: a coloured box and a line of text on each.
$objs = @("<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R 5 0 R 7 0 R] /Count 3 >>")
foreach ($i in 0..2) {
  $draw = "0.2 0.5 0.9 rg 60 500 300 200 re f BT /F1 36 Tf 60 740 Td (Kept page $($i + 1)) Tj ET"
  $objs += "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents $(4 + 2 * $i) 0 R /Resources << /Font << /F1 9 0 R >> >> >>"
  $objs += "<< /Length $($draw.Length) >>`nstream`n$draw`nendstream"
}
$objs += "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"
$pdf = "%PDF-1.4`n"; $at = @()
foreach ($i in 0..($objs.Count - 1)) { $at += $pdf.Length; $pdf += "$($i + 1) 0 obj`n$($objs[$i])`nendobj`n" }
$x = $pdf.Length; $pdf += "xref`n0 $($objs.Count + 1)`n0000000000 65535 f `n"; foreach ($a in $at) { $pdf += ("{0:D10} 00000 n `n" -f $a) }
$pdf += "trailer`n<< /Size $($objs.Count + 1) /Root 1 0 R >>`nstartxref`n$x`n%%EOF`n"; [IO.File]::WriteAllBytes("$work\zz pages.pdf", [Text.Encoding]::ASCII.GetBytes($pdf))
Start-Sleep 2; Keys "{ESC}"; Keys "zz p" 3500; Shot "peek-pdf"; [W]::SetCursorPos(845, 300) | Out-Null; Start-Sleep -Milliseconds 300; [W]::mouse_event(0x0800, 0, 0, -360, 0); Start-Sleep 1; Shot "peek-pdf-down"
# The large look at a PDF: sharp, and one turn of the wheel goes to the next whole page.
Keys " " 3000; Shot "look-pdf"; [W]::SetCursorPos(512, 380) | Out-Null; Start-Sleep -Milliseconds 300; [W]::mouse_event(0x0800, 0, 0, -120, 0); Burst "pdf-turn" 9; Start-Sleep 1; Shot "look-pdf-2"; Keys "{DOWN}" 1500; Shot "look-pdf-3"; Keys "{ESC}" 1500
Keys "{ESC}"; Keys "notes" 1500; Shot "peek-text"; Keys " " 1500; Shot "look-text"; Keys " " 800
[IO.File]::WriteAllLines("$work\zy lines.txt", [string[]](1..6000 | ForEach-Object { "line $_ of six thousand, with a few words after it" })); Start-Sleep 2
Keys "{ESC}"; Keys "zy l" 2000; [W]::SetCursorPos(845, 300) | Out-Null; Start-Sleep -Milliseconds 300; [W]::mouse_event(0x0800, 0, 0, -360, 0); Start-Sleep 1; Shot "peek-lines"; foreach ($i in 1..12) { [W]::mouse_event(0x0800, 0, 0, -30000, 0); Start-Sleep -Milliseconds 80 }; Start-Sleep 1; Shot "peek-lines-end"
python "$PSScriptRoot\avi.py" "$work\zx film.avi" 2>&1 | Out-String; "the film: $((Get-Item "$work\zx film.avi" -ErrorAction SilentlyContinue).Length) bytes"; Start-Sleep 2; Remove-Item "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue
Keys "{ESC}"; Keys "zx f" 2000; Shot "peek-video"; Click 845 300 2500; Shot "peek-video-playing"; Start-Sleep 1; Shot "peek-video-later"; $said = (Get-Content "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue) -join " | "; "the video said: $said"
# The test machine has no graphics card and no sound card, so playing is only reported here, not demanded.
Keys "{ESC}"; Keys "zz t" 1500; Shot "peek-sound"; Click 845 300 2500; Shot "peek-playing"; Start-Sleep 5; Shot "peek-played"; "the player said: " + ((Get-Content "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue) -join " | "); "sound devices on this machine: " + @(Get-CimInstance Win32_SoundDevice).Count
$p.Refresh(); Check (-not $p.HasExited) "a sound plays in the preview without harm"
# A voice message as chat programs save it (Opus in Ogg): the older player part of Windows does not know the kind.
python "$PSScriptRoot\opus.py" "$work\zw voice.ogg" 2>&1 | Out-String; Start-Sleep 2; Remove-Item "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue
Keys "{ESC}"; Keys "zz t" 1500; Keys " " 4000; Shot "look-sound"; Keys "{ESC}" 1500
Keys "zw v" 1500; Keys " " 9000; Shot "look-voice"; "the voice message said: " + ((Get-Content "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue) -join " | "); Keys "{ESC}" 1500
$p.Refresh(); Check (-not $p.HasExited) "a voice message (Opus) in the big preview does no harm"
Keys "{ESC}"; Keys "poster 3" 800
# A tool is installed while the window is open: its button is there as soon as the window is in front again. The settings
# then say what is in them to a screen reader.
$dune = "$env:LOCALAPPDATA\Kept\tools\dune.txt"; New-Item -ItemType Directory -Force (Split-Path $dune) | Out-Null
Set-Content $dune "name=DUNE", "program=C:\Windows\notepad.exe", "button=Open DUNE|"
$other = Start-Process notepad -PassThru; Start-Sleep 3; Stop-Process -Id $other.Id -ErrorAction SilentlyContinue; Start-Sleep 1; [W]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; Start-Sleep 2; Shot "tool-came"
Keys "^," 1500
& pwsh -NoProfile -File "$PSScriptRoot\describe.ps1" ([long]$p.MainWindowHandle) -Sheet | ForEach-Object { $_; if ($_ -like "FAILED*") { $fails++ } }
Remove-Item $dune; Keys "{ESC}" 1500
# The settings behind the gear: the sheet opens beside the files, its pages turn, Esc closes it.
Click 934 122 0; Burst "sheet-in" 14; Start-Sleep 1; Shot "settings"; Click 690 121 1200; Shot "settings-files"; Click 750 121 1200; Shot "settings-windows"; Click 815 121 1200; Shot "settings-tools"; Click 870 121 1200; Shot "settings-about"
# Under every page: the version and the button that looks for a newer one, which says how it went in its place.
Click 930 660 150; Shot "update-looking"; Start-Sleep 12; Shot "update-looked"
Click 630 121 800; [W]::mouse_event(0x0800, 0, 0, -600, 0); Start-Sleep 1; Shot "settings-down"; Keys "{ESC}" 0; Burst "sheet-out" 5; Start-Sleep 1; Shot "settings-closed"
$p.Refresh(); Check ($p.MainWindowTitle -eq "Work - Kept") "the settings open and close"
RightClick 420 456 4000; Shot "filemenu"
& powershell -NoProfile -ExecutionPolicy Bypass -File "$PSScriptRoot\menu.ps1" "$work\Poster 3.png" | ForEach-Object { $_; if ($_ -like "FAILED*") { $fails++ } }
# Its second level, by the keys: first Kept's own, then those that Windows fills only when they open.
Keys "{DOWN}{DOWN}" 300; Keys "{RIGHT}" 800; Shot "filemenu-convert"; Check ([W]::Menus() -eq 2) "the keys open the menu below a line ($([W]::Menus()))"; Keys "{ESC}" 500
Keys "h" 2500; Shot "filemenu-openwith"; "levels after Open with: $([W]::Menus())"; Keys "{LEFT}" 500; Keys "n" 2500; Shot "filemenu-sendto"; "levels after Send to: $([W]::Menus())"; Keys "{ESC}" 500; Keys "{ESC}" 500; Keys "{ESC}" 500
$p.CloseMainWindow() | Out-Null; Start-Sleep 2

} else {
  # The other parts begin from a folder that was open before, in a dark Windows, as they do after the first part.
  Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize AppsUseLightTheme 0
  $p.CloseMainWindow() | Out-Null; Start-Sleep 2
}

if ($Part -in "all", "looks") {
# Looks of one's own, set the way the Look menu saves them.
function Look($name, $lines) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
  $f = "$env:LOCALAPPDATA\Kept\settings.txt"
  $keep = Get-Content $f | Where-Object { $_ -notmatch '^(style|dark|palette|accent|back|folders|font|text|room|color|tag|preview|view|folder|language|sizes|kit_style[a-z_]*)=' }
  [IO.File]::WriteAllLines($f, @($keep) + $lines)
  $q = Start-Process $Exe -PassThru; Start-Sleep 4; $q.Refresh()
  [W]::SetForegroundWindow($q.MainWindowHandle) | Out-Null; Keys "poster 2" 2500; Shot $name
  Check ($q.MainWindowTitle -eq "Work - Kept") "the look '$name' opens"
  if ($name -eq "arabic-dark") { RightClick 600 549 4000; Shot "arabic-dark-menu"; Keys "{ESC}" 500; Keys "{ESC}" 500; RightClick 927 341 300; MenuUp | Out-Null; Shot "arabic-dark-place-menu"; Keys "{ESC}" 500; Click 86 122 1500; Shot "arabic-dark-settings"; Click 117 121 1200; Shot "arabic-dark-settings-about"; Keys "{ESC}" 800 }
  if ($name -eq "groups-dark") { RightClick 600 549 4000; Shot "dark-menu"; Keys "{ESC}" 500; Keys "{ESC}" 500; RightClick 97 341 300; MenuUp | Out-Null; Shot "dark-place-menu"; Keys "{ESC}" 500; Click 410 122 1000; Shot "dark-sort-menu"; Keys "{ESC}" 500 }
  if ($name -eq "groups-icons") { New-Item -ItemType Directory -Force "C:\Hollow" | Out-Null; Keys "^l" 800; Keys "C:\Hollow{ENTER}" 3000; Shot "empty-folder"; $q.Refresh(); Check ($q.MainWindowTitle -eq "Hollow - Kept") "an empty folder opens: $($q.MainWindowTitle)"; Keys "%{LEFT}" 2000 }
  if ($name -eq "tags") { Click 75 503 2000; Shot "tagged" }
  if ($name -eq "arabic") { Click 332 122 1500; Shot "arabic-more"; Keys "{ESC}" 500; RightClick 600 549 4000; Shot "arabic-menu"; Keys "{ESC}" 500; Keys "{ESC}" 500; Click 86 122 1500; Shot "arabic-settings"; Click 330 121 1200; Shot "arabic-settings-files"; Keys "{ESC}" 800 }
  # Pulled wider and narrower by another program: the files glide to their new columns, and every size is drawn.
  if ($name -eq "pull") {
    New-Item -ItemType Directory -Force "C:\Pull" | Out-Null; foreach ($n in 1..14) { Copy-Item "$work\Poster $(($n % 4) + 1).png" "C:\Pull\Picture $n.png" }
    Keys "^l" 800; Keys "C:\Pull{ENTER}" 4000; $h = $q.MainWindowHandle; Shot "pull-before"; [W]::SetCursorPos(1020, 740) | Out-Null; Start-Sleep 1; $first = Screen
    Remove-Item $env:KEPT_FRAMES -ErrorAction SilentlyContinue; $was = [W]::Place($h)
    $pull = [W]::Pull($h, 1024, 720, 1000, 520, 90); $took = $pull.GetAwaiter().GetResult(); Start-Sleep 1; Shot "pull-after"
    $lines = @(Get-Content $env:KEPT_FRAMES | ForEach-Object { ,($_ -split ' ') }); $sizes = @($lines | ForEach-Object { $_[2] } | Select-Object -Unique).Count; $columns = @($lines | ForEach-Object { $_[3] } | Select-Object -Unique)
    function Middle($all, $part) { $s = @($all | ForEach-Object { [double]$_ } | Sort-Object); $s[[int](($s.Count - 1) * $part)] }
    "        pulled: $($took.Count) sizes sent, $($lines.Count) frames, columns $($columns -join ' '); a frame every $(Middle ($lines | % { $_[0] }) 0.5) ms (95 %: $(Middle ($lines | % { $_[0] }) 0.95)), drawn in $(Middle ($lines | % { $_[1] }) 0.5) ms (95 %: $(Middle ($lines | % { $_[1] }) 0.95)); the puller waits $([Math]::Round((Middle $took 0.5), 1)) ms (95 %: $([Math]::Round((Middle $took 0.95), 1)))"
    "        the slowest answers to a size, in ms: $((@($took | Sort-Object -Descending) | Select-Object -First 12 | % { [Math]::Round($_, 1) }) -join ' ')"
    "        frames slower than 8 ms (since the last, drawn, width, columns, after the size): $((@($lines | ? { [double]$_[1] -gt 8 }) | Select-Object -First 14 | % { $_ -join '/' }) -join '  ')"
    Check ($columns.Count -ge 3 -and $lines.Count -ge $sizes -and $sizes -ge 45) "while the window is pulled every size is drawn, through $($columns.Count) numbers of columns ($sizes sizes, $($lines.Count) frames)"
    $pull = [W]::Pull($h, 1024, 720, 1000, 520, 90); Burst "pull" 40; $pull.Wait(); Start-Sleep 1; Shot "pull-still"; [W]::MoveWindow($h, $was[0], $was[1], $was[2] - $was[0], $was[3] - $was[1], $true) | Out-Null; Start-Sleep 1; $off = Differs $first (Screen) ([Math]::Max(0, $was[0]) + 12) ([Math]::Max(0, $was[1]) + 12) ([Math]::Min(1024, $was[2]) - 12) ([Math]::Min(720, $was[3]) - 12); Shot "pull-back"; Check ($off -lt 1.5) "back at its first size the window looks as it did before it was pulled ($off % differs)"; Keys "^l" 800; Keys "$work{ENTER}" 2500
  }
  # The colour wheel: its rim, the colour is worn at once and kept.
  if ($name -eq "wheel") { Click 934 122 2500; [W]::SetCursorPos(780, 499) | Out-Null; Start-Sleep -Milliseconds 300; [W]::SetCursorPos(780, 500) | Out-Null; Start-Sleep -Milliseconds 700; foreach ($n in 1..3) { [W]::mouse_event(0x0800, 0, 0, -120, 0); Start-Sleep -Milliseconds 200 }; Start-Sleep 1; Shot "wheel-before"; DragTo 670 590 700 560; Shot "wheel-held"; LetGo 1200; Shot "wheel-after"; $left = @(Get-Content $f | Where-Object { $_ -like 'kit_style_colour=?*' }) -join ' '; Check ($left -match '=#?[0-9A-Fa-f]{6}$') "the colour wheel gives a colour, and it is kept: $left"
    # The slider to black and back: the colour is still known. The wheel itself never gets darker.
    function Colour { (@(Get-Content $f | Where-Object { $_ -like 'kit_style_colour=*' }) -join ' ') -replace 'kit_style_colour=#?' }
    function Hue { $x = Colour; if ($x -notmatch '^[0-9A-Fa-f]{6}$') { return -1 }; [Drawing.Color]::FromArgb([Convert]::ToInt32($x.Substring(0, 2), 16), [Convert]::ToInt32($x.Substring(2, 2), 16), [Convert]::ToInt32($x.Substring(4, 2), 16)).GetHue() }
    $hue = Hue; DragTo 980 532 768 532; LetGo 1200; Shot "wheel-black"; $dark = Colour
    DragTo 771 532 986 532; LetGo 1200; Shot "wheel-clear"; Check ($dark -match '^0[0-9A-Fa-f]0[0-9A-Fa-f]0[0-9A-Fa-f]$' -and $hue -ge 0 -and [Math]::Abs((Hue) - $hue) -le 4) "the slider goes to black and back to the same colour: $dark, then $(Colour), hue $hue then $(Hue)"
    [W]::mouse_event(0x0800, 0, 0, -120, 0); Start-Sleep 1; Shot "wheel-reset"; Click 817 516 1500; Shot "wheel-reset-done"; Check ((Colour) -eq "") "Reset colour gives the style its own colour back: [$(Colour)]"
    # Resting on a style or pointing at it with the keys changes nothing. Only a click or Enter takes it; Ctrl+Z brings back the one before.
    function Worn { (@(Get-Content $f | Where-Object { $_ -match '^kit_style=' }) -join ' ') -replace 'kit_style=' }
    # What the window wears, by its picture left of the settings.
    function Seen { $b = New-Object Drawing.Bitmap 190, 500; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(20, 100, 0, 0, $b.Size); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Bmp); [Convert]::ToBase64String([Security.Cryptography.SHA256]::Create().ComputeHash($m.ToArray())) }
    foreach ($n in 1..5) { [W]::mouse_event(0x0800, 0, 0, 120, 0); Start-Sleep -Milliseconds 200 }
    [W]::SetCursorPos(500, 600) | Out-Null; Start-Sleep 1; $plain = Seen
    [W]::SetCursorPos(742, 330) | Out-Null; Start-Sleep -Milliseconds 300; [W]::SetCursorPos(744, 331) | Out-Null; Start-Sleep 2; Shot "style-rest"; Check ((Worn) -eq "Windows" -and (Seen) -eq $plain) "resting on a style changes nothing: $(Worn)"
    Click 744 331 1500; [W]::SetCursorPos(500, 600) | Out-Null; Start-Sleep 1; Shot "style-taken"; Check ((Worn) -eq "Linux" -and (Seen) -ne $plain) "a click takes the style: $(Worn)"
    Keys "^z" 1500; Shot "style-undone"; Check ((Worn) -eq "Windows" -and (Seen) -eq $plain) "Ctrl+Z brings the style before back: $(Worn)"
    Keys "{RIGHT}" 1000; Shot "style-by-key"; Check ((Worn) -eq "Windows" -and (Seen) -eq $plain) "the arrow keys only point at a style: $(Worn)"; Keys "{ENTER}" 1500; Check ((Worn) -eq "Mac" -and (Seen) -ne $plain) "Enter takes it: $(Worn)"
    Keys "{ESC}" 800 }
  if ($name -like "liquid-*") { Click 934 122 1500; Shot "$name-settings"; [W]::SetCursorPos(745, 121) | Out-Null; Start-Sleep -Milliseconds 300; [W]::mouse_event(2,0,0,0,0); Start-Sleep -Milliseconds 300; Shot "$name-held"; [W]::mouse_event(4,0,0,0,0); Start-Sleep -Milliseconds 800; Shot "$name-windows"; Keys "{ESC}" 800 }
  if ($name -like "kit-*-dark") { RightClick 600 549 4000; Shot "$name-menu"; Keys "{ESC}" 500; Keys "{ESC}" 500; Click 934 122 1500; Shot "$name-settings"; Keys "{ESC}" 800 }
  if ($name -like "logos-*") { RightClick 600 549 4000; Shot "$name-menu"; Keys "{ESC}" 500; Keys "{ESC}" 500; Click 934 122 1500; Click 815 121 1200; Shot "$name-settings"; Keys "{ESC}" 800 }
  $q.CloseMainWindow() | Out-Null; Start-Sleep 2
}
Look "mac-dark" "style=1", "dark=1", "palette=7", "preview=1", "view=128`t0`t0", "color=E96AA8 c:\work\clients"
Look "sand" "style=0", "dark=0", "palette=2", "font=Georgia", "text=110", "room=2", "accent=BE3A5F", "color=4C8DF0 c:\work\clients"
Look "arabic" "style=0", "dark=0", "language=ar", "preview=1", "tag=5 C:\Work\Clients"
Look "arabic-mac" "style=1", "dark=1", "language=ar", "view=128`t0`t0"
# The logos of our own tools come from Kept itself, not from the program (here Notepad stands in for them).
$linked = "$env:LOCALAPPDATA\Kept\tools"; New-Item -ItemType Directory -Force $linked | Out-Null
foreach ($n in "Snipt", "Typt", "Dockt") { [IO.File]::WriteAllText("$linked\$n.txt", "name=$n`nprogram=C:\Windows\System32\notepad.exe`nbutton=Open|`nfile=Open this|.png|%1") }
Look "logos-dark" "style=0", "dark=1"
Look "logos-light" "style=0", "dark=0"
foreach ($n in "Snipt", "Typt", "Dockt") { Remove-Item "$linked\$n.txt" }
Look "sizes" "style=0", "dark=0", "sizes=1"
# The eight styles all Kashkool programs share, each dark and light, with a colour of one's own in half of them.
foreach ($k in @("Windows", "Mac", "Liquid Glass", "Aero", "Clear", "Linux", "Kashkool", "Frosted")) {
    $n = $k.ToLower().Replace(" ", "-")
    Look "kit-$n-dark" "kit_style=$k", "kit_style_dark=1", "preview=1", "seen=1"
    Look "kit-$n-light" "kit_style=$k", "kit_style_dark=0", "kit_style_colour=$(if ($k -in 'Mac', 'Aero', 'Linux', 'Frosted') { 'E4488F' })", "preview=1", "seen=1"
}
# Liquid glass over a white window, a black one and a busy one: the words have to read on all of them.
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize EnableTransparency 1 -ErrorAction SilentlyContinue
function Ground($kind) {
  $code = @"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
`$b = New-Object Drawing.Bitmap 1024, 768; `$g = [Drawing.Graphics]::FromImage(`$b); `$g.Clear([Drawing.Color]::$(if ($kind -eq 'black') { 'Black' } else { 'White' }))
if ('$kind' -eq 'busy') { `$i = 0; foreach (`$c in 'OrangeRed','Gold','MediumSeaGreen','DodgerBlue','DarkViolet','Black','HotPink','Teal') { foreach (`$k in 0..5) { `$x = (`$i * 197) % 1000; `$y = (`$i * 131) % 740; `$g.FillEllipse((New-Object Drawing.SolidBrush ([Drawing.Color]::FromName(`$c))), `$x - 60, `$y - 60, 90 + (`$i * 13) % 120, 90 + (`$i * 29) % 120); `$i++ } }; `$f = New-Object Drawing.Font 'Segoe UI', 20; foreach (`$y in 0..17) { `$g.DrawString('Words that lie behind the glass, over and over again, black on white', `$f, [Drawing.Brushes]::Black, 0, `$y * 42) } }
if ('$kind' -eq 'words') { `$f = New-Object Drawing.Font 'Segoe UI', 16; foreach (`$k in 0..18) { `$g.DrawString("Dune coffee house, line `$k. The new menus come before the week ends, and the cups are ready.", `$f, [Drawing.Brushes]::Black, 8, 40 * `$k) } }
`$w = New-Object Windows.Forms.Form; `$w.FormBorderStyle = 'None'; `$w.StartPosition = 'Manual'; `$w.Bounds = New-Object Drawing.Rectangle 0, 0, 1024, 768; `$w.BackgroundImage = `$b; `$w.ShowInTaskbar = `$false
[Windows.Forms.Application]::Run(`$w)
"@
  Start-Process pwsh -ArgumentList "-NoProfile", "-WindowStyle", "Hidden", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru
}
foreach ($kind in "white", "black", "busy") {
  $ground = Ground $kind; Start-Sleep 5
  Look "liquid-$kind" "kit_style=Liquid Glass", "preview=1", "seen=1"
  if ($kind -eq "busy") { Look "liquid-light" "kit_style=Liquid Glass", "kit_style_dark=0", "preview=1", "seen=1" }
  Stop-Process $ground.Id -Force
}
# Clear over a page of words: a ground of its own as soon as a window lies under Kept, and none over the desktop.
foreach ($dark in 1, 0) {
  Look "clear-desktop-$dark" "kit_style=Clear", "kit_style_dark=$dark", "seen=1"
  [W]::Bare(); Start-Sleep 2
  $q = Start-Process $Exe -PassThru; Start-Sleep 4; $q.Refresh(); $h = $q.MainWindowHandle; $at = [W]::Place($h)
  # A strip at the foot of the window, where nothing is written: how far its colours are from the ground of the style.
  function Strip { $b = New-Object Drawing.Bitmap 200, 12; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($at[0] + 420, $at[3] - 34, 0, 0, $b.Size); $g.Dispose(); $most = 0; foreach ($x in 0..199) { foreach ($y in 0..11) { $c = $b.GetPixel($x, $y); $v = ($c.R + $c.G + $c.B) / 3; if (-not $dark) { $v = 255 - $v }; $most = [Math]::Max($most, $v) } }; [int]$most }
  $free = Strip; $ground = Ground $(if ($dark) { "white" } else { "black" }); Start-Sleep 5; [W]::SetForegroundWindow($h) | Out-Null; Start-Sleep 2; $over = Strip; Shot "clear-over-$dark"
  Stop-Process $ground.Id -Force; Start-Sleep 2; $again = Strip; Shot "clear-again-$dark"
  Check ($over -le 45) "Clear, dark ${dark}: nothing behind can be read over another window ($over of 255 show through)"
  Check ($again -eq $free -and $free -gt $over) "Clear, dark ${dark}: over the desktop it is as clear as before ($free, then $again)"
  $ground = Ground "words"; Start-Sleep 5; [W]::SetForegroundWindow($h) | Out-Null; Start-Sleep 2; Shot "clear-words-$dark"; Stop-Process $ground.Id -Force
  $q.CloseMainWindow() | Out-Null; Start-Sleep 2
}
# Another Kashkool program makes its style universal while Kept is open: Kept takes it by itself.
$shared = "$env:LOCALAPPDATA\Kashkool Kit"; New-Item -ItemType Directory -Force $shared | Out-Null
$q = Start-Process $Exe -PassThru; Start-Sleep 5
[IO.File]::WriteAllLines("$shared\style.txt", @("look=Linux", "colour=", "dark=", "stamp=1999999999", "by=Dockt")); Start-Sleep 6; Shot "kit-taken"
$now = Get-Content "$env:LOCALAPPDATA\Kept\settings.txt"
Check ($now -contains "kit_style=Linux") "Kept takes the style another Kashkool program made universal, while it is open: $(@($now | Where-Object { $_ -like 'kit_style*' }) -join ' ')"
$q.CloseMainWindow() | Out-Null; Start-Sleep 2; Remove-Item "$shared\style.txt" -ErrorAction SilentlyContinue
Look "arabic-dark" "style=0", "dark=1", "language=ar"
Look "wheel" "kit_style=Windows", "kit_style_dark=1", "preview=1", "seen=1"
Look "groups-icons" "style=0", "dark=0", "view=96`t0`t0`t1"
Look "groups-dark" "style=0", "dark=1", "view=0`t1`t1`t2"
$env:KEPT_FRAMES = "$env:TEMP\kept-frames.txt"; Look "pull" "kit_style=Windows", "kit_style_dark=1", "seen=1", "view=96`t0`t0`t1"; $env:KEPT_FRAMES = $null
Look "tags" "style=0", "dark=0", "tag=5 C:\Work\Clients", "tag=16 C:\Work\Poster 2.png", "tag=66 C:\Work\notes.txt"
# Tabs under the mouse: along the row, out into a window of their own, and into the row of another window.
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
foreach ($n in "One", "Two", "Three") { New-Item -ItemType Directory -Force "C:\Tabs\$n" | Out-Null }
$q = Start-Process $Exe '"C:\Tabs\One"' -PassThru; Start-Sleep 4; $q.Refresh(); $first = $q.MainWindowHandle
[W]::MoveWindow($first, 10, 10, 1000, 500, $true) | Out-Null; [W]::SetForegroundWindow($first) | Out-Null; Start-Sleep 1
foreach ($n in "Two", "Three") { Keys "^t" 800; Keys "^l" 500; Keys "C:\Tabs\$n{ENTER}" 1500 }
Shot "tabs-three"; Check ([W]::Title($first) -eq "Three - Kept") "three tabs: $([W]::Title($first))"
$there = [W]::Place($first); $x = $there[0] + 20 + 2.5 * 240; $y = $there[1] + 26
DragTo $x $y ($there[0] + 100) $y; Shot "tabs-held"; LetGo 800; Shot "tabs-moved"
Keys "^1" 600; Check ([W]::Title($first) -eq "Three - Kept") "a dragged tab stands first: $([W]::Title($first))"
Keys "^3" 600; Check ([W]::Title($first) -eq "Two - Kept") "the others made room: $([W]::Title($first))"
Keys "^1" 600; DragTo ($there[0] + 100) $y 420 420; Shot "tabs-out"; LetGo 1500; Shot "tabs-window"
$open = [W]::Windows(); Check ($open.Count -eq 2) "a tab pulled out of the row is a window ($($open.Count): $(($open | ForEach-Object { [W]::Title($_) }) -join ', '))"
if ($open.Count -eq 2) {
  $new = @($open | Where-Object { $_ -ne $first })[0]; $at = [W]::Place($new); "it stands at $($at -join ' ')"; Check ([W]::Title($new) -eq "Three - Kept") "it shows the same folder: $([W]::Title($new))"
  DragTo ($at[0] + 100) ($at[1] + 26) ($there[0] + 600) $y; Shot "tabs-back"; LetGo 2000; Shot "tabs-home"
  $open = [W]::Windows(); Check ($open.Count -eq 1) "dropped on the row of the other window it goes in there ($($open.Count))"
  Check ([W]::Title($first) -eq "Three - Kept") "and shows there: $([W]::Title($first))"
}
RightClick 120 $y 900; Shot "tabs-menu"; Check ([W]::Menus() -eq 1) "a tab has a menu"; Keys "{ESC}" 500
RightClick 300 78 900; Shot "tabs-crumb-menu"; Keys "{ESC}" 500
Keys "^f" 500; Keys "some words" 300; Keys "^z" 300; Keys "^y" 800; RightClick 760 78 900; Shot "tabs-words-menu"; Check ([W]::Menus() -eq 1) "a text field has a menu"; Keys "{ESC}" 500; Keys "{ESC}" 500
# Small, with a long way and a long name; nothing there; and a place that does not exist.
$deep = "C:\Tabs\A folder with quite a long name in it\Another one that goes on and on\And the last of them all"; New-Item -ItemType Directory -Force $deep | Out-Null; Set-Content "$deep\A very long file name that has no room at all in a window as small as this one, not even in half.txt" "x"
Keys "^l" 500; Keys "$deep{ENTER}" 1500; [W]::MoveWindow($first, 10, 10, 620, 420, $true) | Out-Null; Start-Sleep 1; Shot "small"; Keys "^l" 500; Keys "C:\Not here{ENTER}" 2500; Shot "small-error"; Keys "{ESC}" 500; Keys "{ESC}" 500
[W]::SetForegroundWindow($first) | Out-Null; Keys "^," 1500; Shot "small-settings"; Keys "{ESC}" 800
$q.Refresh(); Check (-not $q.HasExited -and -not [W]::IsHungAppWindow($first)) "Kept is still there after all of it"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1

}

if ($Part -in "all", "programs") {
# The helper for the keys: Windows + E, and keys of one's own.
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class St {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr h, int how);
  public static bool Veiled(IntPtr h) { return (GetWindowLong(h, -20) & 0x80000) != 0; }
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Each e, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  public static int Count(string name) {
    int n = 0; EnumWindows((h, l) => { var c = new System.Text.StringBuilder(64); GetClassName(h, c, 64); if (c.ToString() == name && IsWindowVisible(h)) n++; return true; }, IntPtr.Zero); return n;
  }
  // Every part of a window, for a look at what a program put into its Save window.
  public static string Tree(IntPtr top) {
    var all = new System.Text.StringBuilder();
    EnumChildWindows(top, (h, l) => {
      var c = new System.Text.StringBuilder(64); GetClassName(h, c, 64); var pc = new System.Text.StringBuilder(64); GetClassName(GetParent(h), pc, 64);
      var t = new System.Text.StringBuilder(80); GetWindowText(h, t, 80); RECT r; GetWindowRect(h, out r);
      all.AppendLine("TREE " + c + " id=" + GetDlgCtrlID(h) + " style=" + GetWindowLong(h, -16).ToString("X8") + " shown=" + IsWindowVisible(h) + " in=" + pc + " size=" + (r.Right - r.Left) + "x" + (r.Bottom - r.Top) + " [" + t + "]");
      return true; }, IntPtr.Zero);
    return all.ToString();
  }
}
"@
function Tap($keys) { foreach ($k in $keys) { [W]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds 60 }; [array]::Reverse($keys); foreach ($k in $keys) { [W]::keybd_event($k, 0, 2, 0); Start-Sleep -Milliseconds 60 } }
function Menu { [St]::FindWindow("KeptStart", "Kept Start") }
function Kepts { @(Get-Process Kept -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -like "* - Kept" }).Count }
Get-Process Kept, notepad -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
$f = "$env:LOCALAPPDATA\Kept\settings.txt"
$keep = Get-Content $f | Where-Object { $_ -notmatch '^(style|dark|palette|accent|back|folders|font|text|room|color|tag|preview|view|folder|language|sizes|start|wine|hotkey)=' }
[IO.File]::WriteAllLines($f, @($keep) + @("wine=1", "hotkey=Ctrl+Alt+K"))
# What a version with the clipboard history left behind: its line among what starts with Windows, and what it kept.
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Kept\clipboard" | Out-Null; Set-Content "$env:LOCALAPPDATA\Kept\clipboard\list.bin" "old"
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" "KeptClip" "`"$Exe`" --clip"
$old = Start-Process $Exe "--clip" -PassThru; Start-Sleep 3
Check ($old.HasExited -and -not (Test-Path "$env:LOCALAPPDATA\Kept\clipboard") -and $null -eq (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run").KeptClip) "what the clipboard history left behind is cleared away, and nothing opens for it"
# A stand-in for a program that opens on the Windows key alone (a taskbar, a search). It watches first, so Kept's
# own watching comes in front of it, as it does on a PC where Kept sets its watching anew every half minute.
$lone = "$env:TEMP\kept-lone.txt"; Remove-Item $lone -ErrorAction SilentlyContinue
$watcher = Start-Process pwsh "-NoProfile -File `"$PSScriptRoot\lone.ps1`" `"$lone`"" -PassThru -WindowStyle Hidden
foreach ($n in 1..40) { if (Test-Path $lone) { break }; Start-Sleep -Milliseconds 500 }
Start-Process $Exe "--start"; Start-Sleep 4
Check ((Menu) -ne [IntPtr]::Zero -and -not [St]::IsWindowVisible((Menu))) "the helper for the keys waits unseen"
Tap @(0x5B); Start-Sleep 4; Shot "windows-key"
Check (-not [St]::IsWindowVisible((Menu)) -and (Kepts) -eq 0) "the Windows key alone stays with Windows"; Tap @(0x5B); Start-Sleep 2; Keys "{ESC}" 1000
Tap @(0x5B, 0x45); Start-Sleep 5; Shot "win-e"
Check ((Kepts) -eq 1) "Windows + E opens Kept ($(Kepts))"
$heard = @(Get-Content $lone -ErrorAction SilentlyContinue)
Check ($heard.Count -ge 3 -and $heard[1] -eq "lone" -and $heard[-1] -eq "combo") "a program that opens on the Windows key alone hears Windows + E as two keys, not as the key alone (heard: $($heard -join ' '))"
Stop-Process -Id $watcher.Id -Force -ErrorAction SilentlyContinue
# The letting go of the E gets lost, as on a PC that is busy for a moment: the next Windows + E has to open Kept all the same.
function Windows-Of-Kept { [St]::Count("KeptWindow") }
$had = Windows-Of-Kept; [W]::keybd_event(0x5B, 0, 0, 0); Start-Sleep -Milliseconds 60; [W]::keybd_event(0x45, 0, 0, 0); Start-Sleep -Milliseconds 60; [W]::keybd_event(0x5B, 0, 2, 0); Start-Sleep 4
$one = Windows-Of-Kept; $t = New-Object Text.StringBuilder 300; [St]::GetWindowText([St]::GetForegroundWindow(), $t, 300) | Out-Null; Shot "win-first"
Check ("$t" -like "* - Kept") "and Windows' own Start does not come when the Windows key is let go before the E (in front: $t)"
Tap @(0x5B, 0x45); Start-Sleep 4; $two = Windows-Of-Kept
Check ($one -eq $had + 1 -and $two -eq $had + 2) "Windows + E opens Kept again when the letting go of the E was never heard ($had, $one, $two)"
Get-Process Kept -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -like "* - Kept" } | Stop-Process -Force; Start-Sleep 2
Tap @(0x11, 0x12, 0x4B); Start-Sleep 5
Check ((Kepts) -eq 1) "keys of one's own open Kept from anywhere ($(Kepts))"
Get-Process Kept -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -like "* - Kept" } | Stop-Process -Force; Start-Sleep 1
[IO.File]::WriteAllLines($f, @($keep)); [St]::PostMessage((Menu), 0x8004, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep 3
Check ((Menu) -eq [IntPtr]::Zero) "with nothing left to do the helper ends"

function Front($h) { $shell = New-Object -ComObject WScript.Shell; $id = (Get-Process | Where-Object { $_.MainWindowHandle -eq $h } | Select-Object -First 1).Id; if ($id) { $shell.AppActivate($id) | Out-Null }; [W]::SetForegroundWindow($h) | Out-Null; Start-Sleep -Milliseconds 300 }
# Kept for the Open window of a program: Notepad asks for a file, Kept comes forward, and the file chosen there opens in Notepad.
Get-Process Kept, notepad -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
[IO.File]::WriteAllLines($f, @($keep) + @("dialogs=1"))
Set-Content "$work\chosen in kept.txt" "this came through Kept"
# Looks the whole time at what can be seen of Windows' own Open and Save windows: nothing, not for a moment.
$eye = "$env:TEMP\kept-seen.txt"; Copy-Item (Join-Path (Split-Path $Exe) "tests.exe") "$env:TEMP\looks-on.exe"
$looks = Start-Process "$env:TEMP\looks-on.exe" "seen `"$eye`" #32770" -PassThru -WindowStyle Hidden
function Small { $h = [St]::GetForegroundWindow(); $r = New-Object St+RECT; [St]::GetWindowRect($h, [ref]$r) | Out-Null; $t = New-Object Text.StringBuilder 300; [St]::GetWindowText($h, $t, 300) | Out-Null; "$t" -like "* - Kept" -and ($r.Right - $r.Left) -le 980 -and ($r.Bottom - $r.Top) -le 660 -and $r.Left -gt 0 -and $r.Top -gt 0 }
function Placed { $r = New-Object St+RECT; [St]::GetWindowRect([St]::GetForegroundWindow(), [ref]$r) | Out-Null; @($r.Left, $r.Top, ($r.Right - $r.Left), ($r.Bottom - $r.Top)) }
$env:KEPT_TRACE = "1"
$k = Start-Process $Exe "`"$work`"" -PassThru; Start-Sleep 4
# A program with options of its own in the window (Notepad has "Encoding" and kinds of file): Kept shows them in its
# own small window, and a choice made there is the one the program saves with.
$np = Start-Process notepad -PassThru; Start-Sleep 4; Front ($np.MainWindowHandle) | Out-Null; Start-Sleep 1
Keys "saved through Kept" 500; Keys "^s" 3000; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 2; Shot "pick-own"
"TRACE"; Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | ForEach-Object { "TRACE $_" }
Check (Small) "a window with the program's own options goes through Kept too"
Keys "^a" 300; Keys "own options.txt" 500; Keys "^l" 800; Keys "$work" 500; Keys "{ENTER}" 2500
# The list under "Encoding" opens as a menu: the line after the first is UTF-16 LE.
$at = Placed; Click ($at[0] + 448) ($at[1] + $at[3] - 107) 1500; Shot "pick-own-list"; Keys "{HOME}{DOWN}{ENTER}" 1500
Shot "pick-own-chosen"; Keys "^s" 5000; Shot "pick-own-saved"
$bytes = if (Test-Path "$work\own options.txt") { [IO.File]::ReadAllBytes("$work\own options.txt") } else { @() }
"OWN saved: $($bytes.Count) bytes, begins $(($bytes | Select-Object -First 4 | ForEach-Object { $_.ToString('X2') }) -join ' ')"
Check ($bytes.Count -gt 0) "the program saves under the name and in the folder chosen in Kept"
Check ($bytes.Count -gt 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE) "and with the encoding chosen in Kept"
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process -Force
# A program whose Save window has a tick box, round buttons, a field and a list of its own, as design programs have.
$asked = "$env:TEMP\kept-asked.txt"; Remove-Item $asked -ErrorAction SilentlyContinue
$ask = Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "asks `"$asked`"" -PassThru; Start-Sleep 4; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 3; Shot "pick-asks"
"TREE of the asking program"; [St]::Tree([St]::FindWindow("#32770", "Save As")) -split "`n" | Where-Object { $_ -like "*shown=True*" }
"TRACE"; Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | Select-Object -Last 12 | ForEach-Object { "TRACE $_" }
Check (Small) "a window with a tick box, round buttons, a field and a list goes through Kept"
# Kept writes where each of the program's options stands on the screen; they are pressed there, as a person would.
function Options { $all = @(Get-Content "$env:TEMP\kept-dialogs.txt"); $from = 0; for ($i = 0; $i -lt $all.Count; $i++) { if ($all[$i] -match " KIND \[") { $from = $i } }; @($all | Select-Object -Skip $from | ForEach-Object { if ($_ -match "EXTRA (\w+) (-?\d+) (-?\d+) \[(.*)\] on=(\w+) chosen=(\d+) enabled=(\w+)") { [pscustomobject]@{ Kind = $Matches[1]; X = [int]$Matches[2]; Y = [int]$Matches[3]; Text = $Matches[4]; On = $Matches[5] -eq "true"; Chosen = [int]$Matches[6]; Usable = $Matches[7] -eq "true" } } }) }
function Press($kind, $text, $which = 0) { $o = @(Options | Where-Object { $_.Kind -eq $kind -and ($text -eq "" -or $_.Text -eq $text) })[$which]; if ($o) { Click $o.X $o.Y 1500 } else { "no option $kind $text $which"; $script:fails++ } }
Options | ForEach-Object { "OPTION $($_.Kind) $($_.X) $($_.Y) [$($_.Text)]" }
Check (@(Options).Count -eq 9) "all the program's options show in Kept: kinds of file, tick box, two round choices, field and list, each with its words"
# First the folder, then the options, as in the window of Notepad above.
Keys "^l" 800; Keys "$work" 500; Keys "{ENTER}" 2500
Press "Check" "Use artboards"; Press "Radio" "Range"
Press "Field" ""; Keys "^a" 300; Keys "second" 500
# In the menu that opens, the first Down lands on the first line.
Press "Combo" "" 1; Keys "{DOWN}{DOWN}{DOWN}{ENTER}" 1500
Press "Combo" "" 0; Keys "{DOWN}{DOWN}{ENTER}" 1500; Shot "pick-asks-chosen"
"in front after the choices: $(if (Small) { 'Kept' } else { 'not Kept' })"
Shot "pick-asks-there"; Keys "^s" 5000
$said = "$(Get-Content $asked -ErrorAction SilentlyContinue)"; "ASKED $said"
Check ($said -like "tick=True round=2 field=second list=3 *") "the program saves with every choice made in Kept: the tick, the round choice, the field and the list"
Check ($said -like "*path=$work\drawing.jpg kind=2 *") "and with the kind of file chosen in Kept, the name following it"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force
# How often the window of Windows was seen, large. In the next checks it is meant to come back; those times are not counted at the end.
function Flashes { @(Get-Content $eye | Where-Object { $_ -match "SHOWS (\d+)x(\d+)" -and [int]$Matches[2] -ge 350 }).Count }
$meant = 0; $before = Flashes
# Something hides Kept's window while a program waits for it, as an assistant does with programs it does not work with: the window of Windows is back, to be seen.
foreach ($how in 0, 6) {
  Remove-Item $asked -ErrorAction SilentlyContinue
  Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "asks `"$asked`"" | Out-Null; Start-Sleep 4; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 1
  $was = Small; [St]::ShowWindowAsync([St]::GetForegroundWindow(), $how) | Out-Null; Start-Sleep 4
  $d = [St]::FindWindow("#32770", "Save As"); $at = New-Object St+RECT; [St]::GetWindowRect($d, [ref]$at) | Out-Null; Shot "pick-put-away-$how"
  Check ($was -and [St]::IsWindowVisible($d) -and $at.Left -gt -5000 -and $at.Top -gt -5000 -and -not [St]::Veiled($d)) "with Kept's window $(if ($how) { 'made small' } else { 'hidden' }) by another program, the window of Windows is there to be used (at $($at.Left), $($at.Top))"
  Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
}
Start-Sleep 1; $meant += (Flashes) - $before
# Windows' own windows leave out what does not fit, and so does Kept. A program that answers late, with two round buttons Windows does not know to belong together.
$kinds = "C:\Kinds"; New-Item -ItemType Directory -Force "$kinds\sub", "C:\Kinds away" | Out-Null; foreach ($n in "a.ai", "b.pdf", "c.png", "d.jpg", "e.txt") { Set-Content "$kinds\$n" $n }
$links = New-Object -ComObject WScript.Shell; foreach ($l in @("away", "C:\Kinds away"), @("text", "$kinds\e.txt")) { $k = $links.CreateShortcut("$kinds\$($l[0]).lnk"); $k.TargetPath = $l[1]; $k.Save() }
function Listed { "$(Get-Content "$env:TEMP\kept-dialogs.txt" | Where-Object { $_ -match " LIST " } | Select-Object -Last 1)" -replace "^.*LIST ", "" }
function Ask($how) { Remove-Item $asked -ErrorAction SilentlyContinue; Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "$how `"$asked`" `"$kinds`"" | Out-Null; Start-Sleep 4; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 3 }
function State { (Options | Where-Object { $_.Kind -ne "Label" } | ForEach-Object { "$($_.Kind) $($_.Text) $(if ($_.Kind -eq 'Combo') { $_.Chosen } else { $_.On })$(if (-not $_.Usable) { ' greyed' })" }) -join ", " }
function Said { "$(Get-Content $asked -ErrorAction SilentlyContinue)" }
function One($text) { Options | Where-Object { $_.Text -eq $text } | Select-Object -First 1 }
Ask "options"; Shot "kinds-ai"; "STATE $(State)"; "LISTED $(Listed)"
Check ((Listed) -eq "3 of 8 [sub|a.ai|away.lnk]") "with drawings chosen, only drawings, folders and a shortcut to a folder show: $(Listed)"
Check ((One "All").On -and -not (One "Range:").On -and -not (One "1-9").Usable) "All is chosen, Range is not, and its field is greyed, as in the program"
Press "Radio" "Range:"; Start-Sleep 1; "STATE $(State)"; Shot "kinds-range"
Check ((One "Range:").On -and -not (One "All").On -and (One "1-9").Usable) "choosing Range clears All, though the program does so late, and its field can be used"
Press "Radio" "All"; Start-Sleep 1; "STATE $(State)"
Check ((One "All").On -and -not (One "Range:").On -and -not (One "1-9").Usable) "and choosing All again clears Range"
Press "Radio" "Range:"; Press "Field" "1-9"; Keys "^a" 300; Keys "2-4" 500
Press "Radio" "Print"; Start-Sleep 1; "STATE $(State)"
Check ((One "Print").On -and -not (One "Screen").On -and (One "Range:").On) "the second pair of round buttons is a pair of its own"
Press "Check" "Use artboards"; Start-Sleep 1; "STATE $(State)"
Check (-not (One "Print").Usable -and -not (One "Screen").Usable) "a tick taken away in the program greys what depends on it, in Kept too"
Press "Check" "Use artboards"; Start-Sleep 1; Check ((One "Print").Usable -and (One "Use artboards").On) "and the tick brings it back"
Press "Combo" "" 0; Keys "{DOWN}{DOWN}{ENTER}" 2500; "STATE $(State)"; "LISTED $(Listed)"; Shot "kinds-pictures"
Check ((Listed) -eq "4 of 8 [sub|away.lnk|c.png|d.jpg]" -and (One "Suffix")) "with pictures chosen the list follows at once, and the option that is there only for pictures shows: $(Listed)"
Press "Check" "Suffix"; "STATE $(State)"; Shot "kinds-before"; Keys "^s" 5000; "ASKED $(Said)"
Check ((Said) -like "all=False range=True field=2-4 heard=2-4 suffix=True artboards=True for=2 kind=2 path=$kinds\poster.*") "the program has exactly what Kept showed"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
# A program whose two choices both keep their mark: Kept does not pretend, the window of Windows comes back.
$before = Flashes; Ask "stuck"; Press "Radio" "Range:"; Start-Sleep 4; Shot "kinds-stuck"; $d = [St]::FindWindow("#32770", "Export"); $at = New-Object St+RECT; [St]::GetWindowRect($d, [ref]$at) | Out-Null
Check ([St]::IsWindowVisible($d) -and $at.Left -gt -5000 -and -not [St]::Veiled($d)) "where two choices stay marked, the program's own window comes back instead of a wrong picture"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
$meant += (Flashes) - $before
# Several files at once, a name typed, a pattern typed, and a folder.
Ask "several"; Shot "kinds-several"; "LISTED $(Listed)"; Check ((Listed) -eq "4 of 8 [sub|away.lnk|c.png|d.jpg]") "a window for opening shows only its kind of file: $(Listed)"; Keys "c" 700; Shot "kinds-typing"; Keys "{DOWN}" 500; Keys "+{DOWN}" 700; Shot "kinds-two"; Keys "{ENTER}" 4000; "ASKED $(Said)"
Check ((Said) -eq "2 [$kinds\c.png|$kinds\d.jpg]") "two files chosen in Kept both go to the program: $(Said)"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
# What is typed in the name: a pattern, a folder to go to, and a whole path. And a search in the window.
Ask "several"; $r = New-Object St+RECT; [St]::GetWindowRect([St]::GetForegroundWindow(), [ref]$r) | Out-Null
function Name($text) { Click ($r.Left + 300) ($r.Bottom - 53) 500; Keys "^a" 300; Keys "$text{ENTER}" 2500 }
Keys "^f" 800; Keys "kept no such" 200; Keys "^a" 200; Keys "b.pdf" 3000; Shot "kinds-search"; "LISTED $(Listed)"; Check ((Listed) -like "0 of *") "a search in the window leaves out the other kinds too: $(Listed)"; Keys "{ESC}" 1500
Name "*.ai"; "LISTED $(Listed)"; Check ((Listed) -eq "3 of 8 [sub|a.ai|away.lnk]") "a pattern typed as the name shows only what fits it: $(Listed)"
Name "sub"; "LISTED $(Listed)"; Shot "kinds-typed-folder"; Check ((Small) -and (Listed) -like "0 of 0*") "a folder typed as the name is gone to"
Name "$kinds"; Keys "^a" 200; Keys "not there{ENTER}" 1500; Shot "kinds-missing"; Check ((Small) -and -not (Said)) "a name that is not there: Kept's window stays and says so"
Keys "^a{DEL}" 300; Keys "{ENTER}" 1500; Check ((Small) -and -not (Said)) "Enter with no name does nothing"
Name "$kinds\c.png"; Start-Sleep 2; "ASKED $(Said)"; Check ((Said) -eq "1 [$kinds\c.png]") "a whole path typed as the name goes to the program: $(Said)"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
# From the keyboard alone, right after the window came: a path in quotation marks, and a name without its ending.
Ask "several"; Set-Clipboard "`"$kinds\d.jpg`""; Keys "^v" 700; Shot "kinds-pasted"; Keys "{ENTER}" 4000; Check ((Said) -eq "1 [$kinds\d.jpg]") "a path pasted at once goes to the program: $(Said)"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
Ask "several"; Keys "c" 300; Keys "{ENTER}" 4000; Check ((Said) -eq "1 [$kinds\c.png]") "the beginning of a name and Enter are enough: $(Said)"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
Remove-Item "$kinds\c.png", "$kinds\d.jpg"; Ask "several"; Remove-Item "$kinds\sub", "$kinds\away.lnk" -Recurse; Start-Sleep 2; Shot "kinds-none"; "LISTED $(Listed)"; Keys "{ESC}" 2500; New-Item -ItemType Directory "$kinds\sub" | Out-Null; Check ((Said) -like "closed:*") "Esc cancels"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
Ask "folder"; Shot "kinds-folder"; "TREE of the window for a folder"; [St]::Tree([St]::FindWindow("#32770", "Where to keep it")) -split "`n" | Where-Object { $_ -like "*in=#32770*" }; "LISTED $(Listed)"
Check ((Listed) -eq "1 of 5 [sub]") "a program that asks for a folder sees only folders: $(Listed)"
Keys "s" 700; Shot "kinds-folder-chosen"; $k = Options; $r = New-Object St+RECT; [St]::GetWindowRect([St]::GetForegroundWindow(), [ref]$r) | Out-Null; "FOLDER window $($r.Left) $($r.Top) $($r.Right) $($r.Bottom)"
Click ($r.Right - 160) ($r.Bottom - 53) 4000; Shot "kinds-folder-given"; "ASKED $(Said)"
Check ((Said) -eq "1 [$kinds\sub]") "and gets the folder that is selected: $(Said)"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
# A program that saves a file lying in a folder: Kept's window begins in that folder, not in Downloads.
function Begins { "$(Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | Where-Object { $_ -match "begins in \[" } | Select-Object -Last 1)" }
New-Item -ItemType Directory -Force "C:\Beside the file" | Out-Null; Remove-Item $asked -ErrorAction SilentlyContinue
Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "asks `"$asked`" `"C:\Beside the file`"" | Out-Null; Start-Sleep 4; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 2; Shot "pick-beside"
"BEGINS $(Begins)"
Check ((Begins) -like "*begins in ?C:\Beside the file?*") "a Save window begins in the folder the program gives it: where the file being saved lies"
Keys "^s" 5000; $said = "$(Get-Content $asked -ErrorAction SilentlyContinue)"; "ASKED $said"
Check ($said -like "*path=C:\Beside the file\drawing.png*") "and the file is saved there"
Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force
# The same program again, this time without a folder: Windows remembers where it saved last, and Kept begins there.
Remove-Item $asked -ErrorAction SilentlyContinue
Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "asks `"$asked`"" | Out-Null; Start-Sleep 4; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 2
"BEGINS AGAIN $(Begins)"
Check ((Begins) -like "*begins in ?C:\Beside the file?*") "the next time, the same program begins where it saved last"
# Its size: roomy, never the one another program squeezed it into, and the one somebody pulls it to.
function Next-One { Keys "{ESC}" 2000; Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force; Remove-Item $asked -ErrorAction SilentlyContinue; Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "asks `"$asked`"" | Out-Null; Start-Sleep 4; foreach ($n in 1..25) { if (Small) { break }; Start-Sleep 1 }; Start-Sleep 2; Placed }
$roomy = Placed; Check ($roomy[2] -ge 900 -and $roomy[3] -ge 600) "it opens roomy: $($roomy -join ', ')"
[W]::MoveWindow([St]::GetForegroundWindow(), 30, 30, 600, 500, $true) | Out-Null; Start-Sleep 1; $now = Placed; $again = Next-One
Check ($now[2] -eq 600 -and $again[2] -eq $roomy[2] -and $again[3] -eq $roomy[3]) "squeezed by another program to $($now -join ', '), the next one is roomy again: $($again -join ', ')"
$l = Placed; DragTo ($l[0] + $l[2] - 3) ($l[1] + $l[3] - 3) ($l[0] + $l[2] - 163) ($l[1] + $l[3] - 83); LetGo 1000; $given = Placed; Shot "pick-pulled"; $again = Next-One
Check ($given[2] -lt $l[2] - 100 -and $again[2] -eq $given[2] -and $again[3] -eq $given[3]) "pulled by hand to $($given -join ', '), the next one has that size: $($again -join ', ')"
$l = Placed; DragTo ($l[0] + $l[2] - 3) ($l[1] + $l[3] - 3) ($l[0] + $l[2] + 157) ($l[1] + $l[3] + 77); LetGo 1000
Keys "{ESC}" 2000; Get-Process tests -ErrorAction SilentlyContinue | Stop-Process -Force
# A browser has plain windows: Kept comes for saving a page and for choosing a file to send.
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
[IO.File]::WriteAllText("$work\page.html", "<html><head><meta charset='utf-8'><title>$([char]0x635)$([char]0x641)$([char]0x62D)$([char]0x629) Kept</title></head><body><input type='file' id='f' autofocus></body></html>", [Text.Encoding]::UTF8)
New-Item -ItemType Directory "$work\Fresh\saved here" -Force | Out-Null
$b = Start-Process $edge "--no-first-run --no-default-browser-check --user-data-dir=`"$env:TEMP\edge-kept`" `"$work\page.html`"" -PassThru; Start-Sleep 12
# A slow machine takes longer to show the browser: wait for its window, then until it really is in front.
$bw = 0; foreach ($try in 1..15) { $bw = (Get-Process msedge -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle; if ($bw) { break }; Start-Sleep 2 }
[W]::MoveWindow($bw, 20, 10, 985, 690, $true) | Out-Null
foreach ($try in 1..5) { Front $bw; Start-Sleep 1; if ([St]::GetForegroundWindow() -eq $bw) { break } }
"BROWSER window $bw, in front: $([St]::GetForegroundWindow() -eq $bw)"
# And until the page itself is there: its name is in the title then.
foreach ($n in 1..60) { if ((Get-Process msedge -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -eq $bw } | Select-Object -First 1).MainWindowTitle -like "*Kept*") { break }; Start-Sleep 1 }; "the page took $n s"; Start-Sleep 1
# Choosing a file to send.
Click 75 114 8000
# The first click may only wake the browser.
if (-not (Small) -and [St]::FindWindow("#32770", "Open") -eq [IntPtr]::Zero) { Click 75 114 8000 }
Shot "pick"
"TREE of the browser's Open"; [St]::Tree([St]::FindWindow("#32770", "Open")) -split "`n" | Where-Object { $_ -like "*in=#32770*" }
"TRACE"; Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | ForEach-Object { "TRACE $_" }
Check (Small) "when a browser asks for a file, a small window of Kept comes forward in the middle"
Keys "^l" 800; Keys "$work" 500; Keys "{ENTER}" 2500; Keys "chosen" 1500; Keys "{ENTER}" 4000; Shot "picked"
Check (-not (Small) -and [St]::FindWindow("#32770", "Open") -eq [IntPtr]::Zero) "the file chosen in Kept goes to the browser, and both windows are gone"
# Esc means Cancel: the program is told that nothing was chosen.
Front $bw; Start-Sleep 1; Click 75 114 6000
# The first click after another window closed may only wake the browser.
if (-not (Small) -and [St]::FindWindow("#32770", "Open") -eq [IntPtr]::Zero) { Click 75 114 6000 }
Shot "pick-again"; Keys "{ESC}" 2000; Shot "pick-back"
"TRACE"; Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | Select-Object -Last 8 | ForEach-Object { "TRACE $_" }
$back = [St]::FindWindow("#32770", "Open")
Check (($back -eq [IntPtr]::Zero -or -not [St]::IsWindowVisible($back)) -and -not (Small)) "Esc in Kept cancels, as Cancel in the window of Windows does: nothing is left waiting"
Keys "{ESC}" 1500
# Saving: Kept comes with the name in its own strip, begins in Downloads, and saves without the window of Windows.
Front $bw; Keys "^s" 8000; Shot "save-pick"
Check (Small) "when a browser wants to save, a small window of Kept comes forward"
$t = New-Object Text.StringBuilder 300; [St]::GetWindowText([St]::GetForegroundWindow(), $t, 300) | Out-Null; Check ("$t" -eq "Downloads - Kept") "and saving begins in Downloads: $t"
Keys "^l" 800; Keys "$work\Fresh\saved here" 500; Keys "{ENTER}" 2500; Keys "^s" 5000; Shot "save-done"
$saved = @(Get-ChildItem "$work\Fresh\saved here" -Filter *.html)
Check ($saved.Count -eq 1 -and @($saved[0].Name.ToCharArray() | Where-Object { [int]$_ -gt 1500 }).Count -eq 4) "the page is saved in the folder chosen in Kept, under its own Arabic name: $($saved.Name -join ', ')"
Check ([St]::FindWindow("#32770", "Save As") -eq [IntPtr]::Zero) "and the window of Windows is gone, not waiting"
# Under a name typed in Kept.
Front $bw; Keys "^s" 7000; Keys "^a" 300; Keys "named in kept" 500; Keys "^l" 800; Keys "$work\Fresh\saved here" 500; Keys "{ENTER}" 2500; Shot "save-name"; Keys "^s" 5000; Shot "save-named"
Check (@(Get-ChildItem "$work\Fresh\saved here\named in kept*" -File).Count -eq 1) "a name typed in Kept is the name the file gets: $((Get-ChildItem "$work\Fresh\saved here").Name -join ', ')"
# From here on the window of Windows may show: it has a question to ask.
$flashed = @(Get-Content $eye | Where-Object { $_ -match "SHOWS (\d+)x(\d+)" -and [int]$Matches[2] -ge 350 })
# Over a file that is there already: Windows asks whether to replace it, and that question must be in sight.
$there = "$work\Fresh\saved here\named in kept.html"; Set-Content $there "the work of someone"; $was = (Get-FileHash $there).Hash
Front $bw; Keys "^s" 7000; Keys "^a" 300; Keys "named in kept" 500; Keys "^l" 800; Keys "$work\Fresh\saved here" 500; Keys "{ENTER}" 2500; Keys "^s" 3000
# On a busy PC Windows takes up to nine seconds for its first question.
foreach ($n in 1..30) { $q = [St]::FindWindow("#32770", "Confirm Save As"); if ($q -ne [IntPtr]::Zero -and [St]::IsWindowVisible($q)) { break }; "waiting for the question"; Start-Sleep 1 }; Start-Sleep 2; Shot "save-replace"
$front = [St]::FindWindow("#32770", "Confirm Save As"); $place = New-Object St+RECT; [St]::GetWindowRect($front, [ref]$place) | Out-Null
Check ($front -ne [IntPtr]::Zero -and [St]::IsWindowVisible($front) -and $place.Left -gt -100 -and $place.Top -gt -100) "the question whether to replace shows on the screen, at $($place.Left), $($place.Top)"
Check ([St]::GetForegroundWindow() -eq $front) "and it has the keyboard, so Y, N and Esc answer it"
Check ((Get-FileHash $there).Hash -eq $was) "and until it is answered the file is as it was: $((Get-ChildItem "$work\Fresh\saved here").Name -join ', ')"
Keys "{ESC}" 1500; Keys "{ESC}" 1500
Get-Process Kept, notepad, msedge -ErrorAction SilentlyContinue | Stop-Process -Force
"TRACE"; Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | Select-Object -Last 60 | ForEach-Object { "TRACE $_" }
"SEEN of the windows of Windows"; Get-Content $eye | ForEach-Object { "SEEN $_" }; $looks | Stop-Process -Force -ErrorAction SilentlyContinue
Check ($flashed.Count -eq $meant) "the window of Windows is never to be seen, not even before Kept comes ($($flashed.Count - $meant) times; $meant times it was meant to come back)"
}
"$fails failed"
if ($fails) { exit 1 }
