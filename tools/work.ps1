# Kept's own window for work on files: does it show, pause, stop without half a file, ask before replacing, name the
# program that holds a file, and ask before deleting for good? The pictures are there to be looked at.
param([string]$Exe = ".\Kept.exe")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, int e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  public static int[] Box(IntPtr h) { R r; GetWindowRect(h, out r); return new int[] { r.l, r.t, r.r - r.l, r.b - r.t }; }
  public static string Text(IntPtr h) { var s = new StringBuilder(300); GetWindowText(h, s, 300); return s.ToString(); }
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int p);
  public static string Owner(IntPtr h) { int p; GetWindowThreadProcessId(h, out p); try { return System.Diagnostics.Process.GetProcessById(p).ProcessName; } catch { return "?"; } }
  [StructLayout(LayoutKind.Sequential)] struct C { public IntPtr d; public int n; public IntPtr p; }
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, ref C l);
  public static int Tell(IntPtr h, string s) { var c = new C { d = (IntPtr)2, n = s.Length * 2, p = Marshal.StringToHGlobalUni(s) }; return (int)SendMessage(h, 0x4A, IntPtr.Zero, ref c); }
}
"@
[M]::SetProcessDPIAware() | Out-Null; $env:KEPT_QUIET = "1"; $env:KASHKOOL_STYLE = "$PWD\work-style"; $fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Ours { $w = [M]::FindWindow("KeptWork", [NullString]::Value); if ($w -ne 0 -and [M]::IsWindowVisible($w)) { $w } else { [IntPtr]::Zero } }
function Theirs { $w = [M]::FindWindow("OperationStatusWindow", [NullString]::Value); $d = [M]::FindWindow("#32770", [NullString]::Value); foreach ($one in $w, $d) { if ($one -ne 0 -and [M]::IsWindowVisible($one) -and [M]::Owner($one) -eq "Kept") { # not what Windows itself has to say meanwhile
      return "[$([M]::Text($one))] of $([M]::Owner($one)), after: $(Get-Date -Format HH:mm:ss)" } } }
function Wait-For($what, $for = 12) { $t = [Diagnostics.Stopwatch]::StartNew(); while ($t.Elapsed.TotalSeconds -lt $for) { if (& $what) { return $true }; $t2 = Theirs; if ($t2) { $script:windows = $t2 }; Start-Sleep -Milliseconds 60 }; $false }
function Asked($for = 12) { Wait-For { $w = Ours; $w -ne 0 -and [M]::Text($w) -notmatch "^\d+%" } $for }
function Gone($for = 60) { Wait-For { (Ours) -eq 0 } $for }
$windows = $null
function Shot($name) {
  Start-Sleep -Milliseconds 300; $w = Ours; if ($w -eq 0) { "        no window for $name"; $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $r = @(0, 0, $s.Width, $s.Height) } else { $r = [M]::Box($w); $r = @(($r[0] - 12), ($r[1] - 12), ($r[2] + 24), ($r[3] + 24)); "        $name : $([M]::Text($w)), $($r[2] - 24) x $($r[3] - 24)" }
  $b = New-Object Drawing.Bitmap $r[2], $r[3]; [Drawing.Graphics]::FromImage($b).CopyFromScreen($r[0], $r[1], 0, 0, $b.Size); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
function Click($x, $y) { $r = [M]::Box((Ours)); [M]::SetCursorPos($r[0] + $x, $r[1] + $y) | Out-Null; Start-Sleep -Milliseconds 150; [M]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -Milliseconds 60; [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -Milliseconds 300 }
$work = "C:\Studio"; $other = "D:\Archive"; New-Item -ItemType Directory -Force $work, $other | Out-Null
function Open($lines = @()) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $data = "$env:LOCALAPPDATA\Kept"; New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]](@("seen=1", "offered=1", "chosen=1", "extensions=1", "view=0`t0`t0`t0") + $lines))
  $script:p = Start-Process $Exe "`"$work`"" -PassThru; foreach ($n in 1..60) { $script:p.Refresh(); if ($script:p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 250 }
  Start-Sleep 2; $script:h = $script:p.MainWindowHandle; Front
}
function Front { [M]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, 900, 640, 0x14) | Out-Null; [M]::SetForegroundWindow($script:h) | Out-Null; Start-Sleep -Milliseconds 400 }
function Paste($files, $cut = $false) {
  $d = New-Object Windows.Forms.DataObject; $l = New-Object Collections.Specialized.StringCollection; foreach ($f in $files) { [void]$l.Add($f) }; $d.SetFileDropList($l)
  $d.SetData("Preferred DropEffect", (New-Object IO.MemoryStream (, [byte[]]($(if ($cut) { 2 } else { 5 }), 0, 0, 0)))); [Windows.Forms.Clipboard]::SetDataObject($d, $true); Start-Sleep -Milliseconds 300; Front; Keys "^v" 100
}
function Same($a, $b) { # the length, and pieces from all over: this machine reads a whole film back far too slowly
  if (-not (Test-Path $a) -or -not (Test-Path $b)) { return $false }; $x = [IO.File]::OpenRead($a); $y = [IO.File]::OpenRead($b); $good = $x.Length -eq $y.Length; $p = New-Object byte[] 65536; $q = New-Object byte[] 65536
  foreach ($n in 0..40) { $at = [int64](($x.Length - 65536) / 40 * $n); $x.Position = $at; $y.Position = $at; [void]$x.Read($p, 0, 65536); [void]$y.Read($q, 0, 65536); if ([Convert]::ToBase64String($p) -ne [Convert]::ToBase64String($q)) { $good = $false } }
  $x.Close(); $y.Close(); $good }
$rest = { @(Get-ChildItem $work, $other -Recurse -Force | Where-Object { $_.Name -like "~*.kept" -or $_.Name -like "*.part*" }).Count }

# A film from the other drive: shown, paused, and at last whole.
$film = "$other\DUNE spring film.mov"; $junk = New-Object byte[] (64MB); (New-Object Random 4).NextBytes($junk); $f = [IO.File]::Create($film); foreach ($i in 1..44) { $f.Write($junk, 0, $junk.Length) }; $f.Close()
$to = "$work\DUNE spring film.mov"; Open; Paste $film
Check (Wait-For { (Ours) -ne 0 }) "Kept's window shows the copy"; Click 372 32; Shot "paused"; Start-Sleep 1; $a = [M]::Text((Ours)); Start-Sleep 3; $b = [M]::Text((Ours)); Check ($a -eq $b -and $a -match "%") "paused, it stands still: $a, $b"
Click 372 32; Check (Wait-For { (Ours) -ne 0 -and [M]::Text((Ours)) -ne $b } 20) "and goes on: $([M]::Text((Ours)))"; Check (Gone 200) "the copy comes to its end"; Check (Same $film $to) "the film is whole"
Remove-Item $to; Start-Sleep 1; Paste $film; $null = Wait-For { (Ours) -ne 0 }; Shot "copy"; Click 408 32; Check (Gone 15) "the cross stops the copy"; Start-Sleep 2; Check (-not (Test-Path $to) -and (& $rest) -eq 0) "and leaves no half film behind, nor a part of it: $(& $rest)"
foreach ($where in "9[0-7]", "9[6-9]") { Remove-Item $to -ErrorAction SilentlyContinue; Paste $film; $late = Wait-For { $w = Ours; $w -ne 0 -and [M]::Text($w) -match "^$where%" } 200; $last = "nothing"; if ($late) { $last = [M]::Text((Ours)); Click 408 32 }; $null = Gone 30; Start-Sleep 2; Check (-not (Test-Path $to) -or (Same $film $to)) "stopped at $last %: no film, or a whole one (there: $(Test-Path $to), parts: $(& $rest))" }
# The older one stays until the new one is complete.
Remove-Item $to -ErrorAction SilentlyContinue; Set-Content $to "the older film"; Start-Sleep 1; Paste $film; Check (Asked) "the same name is asked about"; Shot "replace"; Keys "{ENTER}" 100; $null = Wait-For { $w = Ours; $w -ne 0 -and [M]::Text($w) -match "^\d+%" } 20; Shot "replacing"; Click 408 32; $null = Gone 30; Start-Sleep 1
Check ((Get-Item $to).Length -lt 100 -and (Get-Content $to) -eq "the older film") "stopped while replacing, the older one is still whole"; Check ((& $rest) -eq 0) "and nothing half lies about"
Paste $film; $null = Asked; Keys "{TAB}" 100; Keys "{ENTER}" 100; Start-Sleep 1; $null = Gone 200; Check (@(Get-ChildItem $work -Filter "DUNE spring film*").Count -eq 2) "Keep both keeps both: $((Get-ChildItem $work -Filter 'DUNE*').Name -join ', ')"
Get-ChildItem $work -Filter "DUNE*" | Remove-Item
# A folder into itself: said before anything starts, cut or copied. Beside something that can go, only the folder is left out.
Set-Content "$other\Loose.txt" "words"
foreach ($cut in $true, $false) { Paste $work $cut; Check (Asked) "a folder pasted into itself is refused: $([M]::Text((Ours)))"; Shot "into-itself-$cut"; Keys "{ENTER}" 100; Check (Gone 15) "and one press closes it" }
Paste @($work, "$other\Loose.txt"); $null = Asked; Shot "into-itself-two"; Keys "{ENTER}" 100; $null = Gone 15; Start-Sleep 1; Check ((Test-Path "$work\Loose.txt") -and -not (Test-Path "$work\Studio")) "the file beside it is copied all the same"
# With Kept in Arabic a copy beside the original has an Arabic name, and the ending stays.
Open @("language=ar"); foreach ($n in 1, 2) { Paste "$work\Loose.txt"; $null = Gone 15; Start-Sleep 1 }; $word = -join ([char[]](0x646, 0x633, 0x62E, 0x629))
Check ((Test-Path "$work\Loose - $word.txt") -and (Test-Path "$work\Loose - $word (2).txt")) "copies have Arabic names: $((Get-ChildItem $work).Name -join ', ')"
Paste $work; $null = Asked; Shot "into-itself-arabic"; Keys "{ENTER}" 100; $null = Gone 15; Remove-Item "$work\Loose*", "$other\Loose*"; Open
# Folders of one name become one, and the files in them are asked about once for all.
foreach ($i in 1..6) { New-Item -ItemType Directory -Force "$other\Menu\Prints", "$work\Menu\Prints" | Out-Null; Set-Content "$other\Menu\Prints\card $i.txt" "new $i"; if ($i -le 4) { Set-Content "$work\Menu\Prints\card $i.txt" "old $i" } }
Paste "$other\Menu"; $null = Asked; Shot "replace-many"; Keys "{TAB}{TAB}{TAB}" 200; Keys " " 200; Shot "replace-all-ticked"; Keys "+{TAB}+{TAB}+{TAB}" 200; Keys "{ENTER}" 1500; $null = Gone
$now = 1..6 | ForEach-Object { Get-Content "$work\Menu\Prints\card $_.txt" }; Check (($now -join ",") -eq "new 1,new 2,new 3,new 4,new 5,new 6") "one answer for all, and all are replaced: $($now -join ',')"; Check ((& $rest) -eq 0) "and nothing half lies about"
1..4 | ForEach-Object { Set-Content "$work\Menu\Prints\card $_.txt" "old $_" }; Paste "$other\Menu" $true; $null = Asked; Keys "{TAB}{TAB}" 200; Keys "{ENTER}" 700; foreach ($i in 1..8) { if (Asked 2) { Keys "{ENTER}" 700 } }; $null = Gone
Check (@(Get-ChildItem "$other\Menu\Prints").Count -lt 4 -and (Get-Content "$work\Menu\Prints\card 1.txt") -eq "old 1" -and (Get-Content "$other\Menu\Prints\card 1.txt") -eq "new 1") "moved, the skipped one stays where it was, whole on both sides"
# A file another program has open.
Set-Content "$work\Price list.txt" "coffee"; $hold = [IO.File]::Open("$work\Price list.txt", "Open", "ReadWrite", "None"); New-Item -ItemType Directory -Force "$work\Bills" | Out-Null; Start-Sleep 1
$home2 = [M]::FindWindow("KeptHome", [NullString]::Value); $said = [M]::Tell($home2, "move`n$work\Bills`n$work\Price list.txt"); Check ($said -eq 2) "another program can hand its files over: $said"
Check (Asked) "a file in use is named"; Shot "in-use"; $hold.Close(); Keys "{ENTER}" 1500; $null = Gone; Check ((Test-Path "$work\Bills\Price list.txt") -and -not (Test-Path "$work\Price list.txt")) "closed there, Try again moves it"
# The same file named twice, as when two programs move it: it has arrived, so nothing is asked.
Set-Content "$work\Wine list.txt" "red"; $null = [M]::Tell($home2, "move`n$work\Bills`n$work\Wine list.txt`n$work\Wine list.txt"); Check (-not (Asked 3)) "a file that has arrived is not asked about"; Check ((Test-Path "$work\Bills\Wine list.txt") -and -not (Test-Path "$work\Wine list.txt")) "and it lies there"
# Deleting: into the bin without a question, for good only after one.
Set-Content "$work\Old menu.txt" "x"; $null = [M]::Tell($home2, "recycle`n`n$work\Old menu.txt"); Start-Sleep 3; $bin = (New-Object -ComObject Shell.Application).NameSpace(10); Check (-not (Test-Path "$work\Old menu.txt") -and @($bin.Items() | Where-Object { $_.Name -like "Old menu*" }).Count) "deleted, it lies in the Recycle Bin"
Get-ChildItem $work | Remove-Item -Recurse -Force; Set-Content "$work\Draft.txt" "x"; Start-Sleep 1; Front; Keys "^a" 300; Keys "+{DEL}" 100; Check (Asked) "deleting for good asks"; Shot "delete"; Keys "{ESC}" 800; Check (Test-Path "$work\Draft.txt") "Escape keeps it"
Front; Keys "^a" 300; Keys "+{DEL}" 100; $null = Asked; Keys "{ENTER}" 1500; Check (-not (Test-Path "$work\Draft.txt")) "Delete for good deletes it"
# Properties: of a file, and of a folder whose files are counted.
Copy-Item "$other\Menu" "$work\Menu" -Recurse; Start-Sleep 1; Front; Keys "^a" 300; Keys "%{ENTER}" 300; Check (Asked 5) "Properties shows in Kept's window"; Start-Sleep 1; Shot "properties-folder"; Keys "{ESC}" 500; Check (Gone 5) "and Escape closes it"
Remove-Item "$work\Menu" -Recurse -Force; Set-Content "$work\Menu for the spring.txt" "coffee"; Start-Sleep 1; Front; Keys "^a" 300; Keys "%{ENTER}" 300; $null = Asked 5; Shot "properties-file"; Keys "{ESC}" 500; Remove-Item "$work\Menu for the spring.txt"
# No Recycle Bin on a drive that can be pulled out: a small one is made for this.
@("create vdisk file=C:\small.vhd maximum=64 type=expandable", "select vdisk file=C:\small.vhd", "attach vdisk", "create partition primary", "format fs=fat32 quick label=CARD", "assign letter=R") | Set-Content disk.txt; diskpart /s disk.txt | Out-Null
if (Test-Path "R:\") {
  Set-Content "$other\Large.bin" "x"; $f = [IO.File]::Create("$other\Large.bin"); $f.Write($junk, 0, $junk.Length); $f.Write($junk, 0, $junk.Length); $f.Close(); $null = [M]::Tell($home2, "copy`nR:\`n$other\Large.bin"); Check (Asked) "no room is said before the copy"; Shot "no-room"; Keys "{ESC}" 800; $null = Gone; Check (-not (Test-Path "R:\Large.bin")) "and nothing is begun"
}
# Only an administrator may write there. This machine is one, so the file itself says no.
New-Item -ItemType Directory -Force "$work\Locked" | Out-Null; icacls "$work\Locked" /deny "*S-1-1-0:(W,AD,WD)" | Out-Null; Set-Content "$other\Note.txt" "x"; $null = [M]::Tell($home2, "copy`n$work\Locked`n$other\Note.txt"); Check (Asked) "no permission is asked about"; Shot "no-permission"; Keys "{ESC}" 800; $null = Gone; icacls "$work\Locked" /remove:d "*S-1-1-0" | Out-Null
# Many small files at once, stopped.
New-Item -ItemType Directory -Force "$other\Many" | Out-Null; $bit = New-Object byte[] (2MB); foreach ($i in 1..900) { [IO.File]::WriteAllBytes("$other\Many\picture $i.jpg", $bit) }
$null = [M]::Tell($home2, "copy`n$work`n$other\Many"); if (Wait-For { (Ours) -ne 0 } 8) { Shot "many"; Click 408 32; $null = Gone 20; Start-Sleep 1; $half = @(Get-ChildItem "$work\Many" -ErrorAction SilentlyContinue | Where-Object { $_.Length -ne 2MB }).Count; Check ($half -eq 0) "many files stopped: none of them is half" } else { "        too quick to be seen" }
# The other styles and Arabic, with a question each.
Set-Content "$other\Menu.txt" "new and longer"; $styles = @(@("mac", "kit_style=Mac", "kit_style_dark=0"), @("kashkool", "kit_style=Kashkool", "kit_style_dark=1"), @("linux", "kit_style=Linux", "kit_style_dark=1"), @("clear", "kit_style=Clear", "kit_style_dark=1"), @("liquid", "kit_style=Liquid Glass", "kit_style_dark=1"), @("arabic", "language=ar"))
foreach ($s in $styles) { Set-Content "$work\Menu.txt" "old"; Open $s[1..9]; Paste "$other\Menu.txt"; $null = Asked; Shot "style-$($s[0])"; Keys "{ESC}" 600 }
Paste $film; $null = Wait-For { (Ours) -ne 0 }; Start-Sleep 1; Shot "copy-arabic"; Click 32 32; $null = Gone 20
$p.Refresh(); Check (-not $p.HasExited) "and Kept is still there"; Check (-not $windows) "no window of Windows itself came up: $windows"
"$fails failed"; exit $fails
