# A walk through Kept as a person takes it: files put together, renamed, looked at and deleted, every menu and page
# opened, in English and Arabic. What can be told is checked; the rest are pictures, to be looked at.
param([string]$Exe = ".\Kept.exe", [string]$Part = "files")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, int e);
  [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  public static bool There(string c) { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, c, null)) != IntPtr.Zero) if (IsWindowVisible(h)) return true; return false; }
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr value, uint flags);
}
"@
[M]::SetProcessDPIAware() | Out-Null; $env:KEPT_QUIET = "1"; $env:KASHKOOL_STYLE = "$PWD\probe-style"; $fails = 0; $n = 0
[M]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Shot($name) {
  $script:n++; $b = New-Object Drawing.Bitmap 1024, 740; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $('{0:d2}' -f $script:n)-$name " + [Convert]::ToBase64String($m.ToArray())
}
function Point($x, $y, $wait = 250) { [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds $wait }
function Click($x, $y, $wait = 700) { Point $x $y; [M]::mouse_event(2, 0, 0, 0, 0); [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -Milliseconds $wait }
function Right($x, $y, $wait = 1200) { Point $x $y; [M]::mouse_event(8, 0, 0, 0, 0); [M]::mouse_event(16, 0, 0, 0, 0); Start-Sleep -Milliseconds $wait }
function Title { $script:p.Refresh(); $script:p.MainWindowTitle }
function Alive($what) { $script:p.Refresh(); Check (-not $script:p.HasExited -and -not [M]::IsHungAppWindow($script:h)) "alive: $what" }
function Open($lines, $where = $work) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
  $data = "$env:LOCALAPPDATA\Kept"; New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]](@("seen=1", "offered=1", "chosen=1", "extensions=1") + $lines))
  $script:p = Start-Process $Exe "`"$where`"" -PassThru; foreach ($i in 1..60) { $script:p.Refresh(); if ($script:p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 250 }
  Start-Sleep 2; $script:h = $script:p.MainWindowHandle; [M]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, 1010, 700, 0x14) | Out-Null; [M]::SetForegroundWindow($script:h) | Out-Null; Start-Sleep 1; Point 600 640
}
function Until($what, $for = 10) { $t = [Diagnostics.Stopwatch]::StartNew(); while ($t.Elapsed.TotalSeconds -lt $for) { if (& $what) { return $true }; Start-Sleep -Milliseconds 200 }; $false }
$work = "C:\Studio"; $other = "C:\Archive"
foreach ($d in "$work\Clients\Prints", "$work\Exports", "$work\Brand", "$other\Clients\Prints") { New-Item -ItemType Directory -Force $d | Out-Null }
function Picture($to, $r, $g0, $b0, $w, $t) { $b = New-Object Drawing.Bitmap $w, $t; $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb($r, $g0, $b0)); $g.FillEllipse([Drawing.Brushes]::White, $w / 4, $t / 4, $w / 2, $t / 2); $b.Save($to) }
Picture "$work\Poster A2.png" 217 119 87 900 1200; Picture "$work\Web banner.jpg" 40 95 184 1600 500; Picture "$work\Cups.png" 80 160 90 1000 1000
Set-Content "$work\Brief.txt" ("DUNE coffee wants a poster for the spring.`r`n" * 12); Set-Content "$work\Prices.csv" "cup,4`r`npot,9"
[IO.File]::WriteAllText("$work\Letter.rtf", '{\rtf1\ansi{\fonttbl{\f0 Georgia;}}\f0\fs56 DUNE coffee\par\fs28 An offer for the \b new shop\b0 .\par}')
Copy-Item "$PSScriptRoot\..\tests\samples\Report.pdf" "$work\Report.pdf"
$arabic = -join ([char[]](0x645, 0x644, 0x635, 0x642)); Picture "$work\$arabic 2027.png" 160 80 200 700 900
Set-Content "$work\A name that goes on and on, for the campaign of the spring season with every size and every language in it, final version.txt" "x"
Set-Content "$work\Clients\List.txt" "old"; Set-Content "$other\Clients\New one.txt" "new"; Set-Content "$other\Clients\Prints\Card.txt" "card"
function Paste($files, $cut = $false) {
  $d = New-Object Windows.Forms.DataObject; $l = New-Object Collections.Specialized.StringCollection; foreach ($f in $files) { [void]$l.Add($f) }; $d.SetFileDropList($l)
  $d.SetData("Preferred DropEffect", (New-Object IO.MemoryStream (, [byte[]]($(if ($cut) { 2 } else { 5 }), 0, 0, 0)))); [Windows.Forms.Clipboard]::SetDataObject($d, $true); Start-Sleep -Milliseconds 300; [M]::SetForegroundWindow($script:h) | Out-Null; Keys "^v" 1800
}
$details = "view=0`t0`t0`t0"

if ($Part -eq "files") {
  # One folder put into another of the same name, and taken back.
  Open @("kit_style=Windows", "kit_style_dark=1", $details); Shot "start"
  Paste "$other\Clients"; Shot "merge"; Check (Until { (Test-Path "$work\Clients\New one.txt") -and (Test-Path "$work\Clients\Prints\Card.txt") }) "folders of one name become one"
  Keys "^z" 2000; Shot "merge-undone"; Check (-not (Test-Path "$work\Clients\New one.txt") -and -not (Test-Path "$work\Clients\Prints\Card.txt") -and (Get-Content "$work\Clients\List.txt") -eq "old") "Ctrl+Z takes out what came in and leaves the rest"
  # Moved, and back.
  Paste "$other\Clients" $true; Check (Until { (Test-Path "$work\Clients\New one.txt") -and -not (Test-Path "$other\Clients\New one.txt") }) "moved into it"
  Keys "^z" 2000; Check ((Test-Path "$other\Clients\New one.txt") -and -not (Test-Path "$work\Clients\New one.txt") -and (Test-Path "$work\Clients\List.txt")) "and Ctrl+Z moves them back"
  # A folder that is open in another tab gets a new name.
  Keys "{ESC}"; Keys "^t" 900; Keys "^l" 400; Keys "$work\Clients{ENTER}" 1500; Check ((Title) -like "Clients*") "a second tab: $(Title)"
  Keys "^+{TAB}" 900; Check ((Title) -like "Studio*") "back to the first: $(Title)"; Keys "clients" 900; Keys "{F2}" 500; Keys "^a" 200; Keys "Customers" 200; Shot "renaming"; Keys "{ENTER}" 1500
  Check (Test-Path "$work\Customers\List.txt") "the folder has its new name"; Keys "^{TAB}" 1200; Check ((Title) -like "Customers*") "and the other tab went along: $(Title)"; Shot "renamed-tab"
  Keys "^w" 900; Keys "^+t" 1200; Check ((Title) -like "Customers*") "a closed tab comes back: $(Title)"; Keys "^w" 900
  # Ctrl+Z while the job before it still runs: it waits for that one and takes nothing older back.
  New-Item -ItemType Directory -Force C:\Many | Out-Null; foreach ($i in 1..3000) { [IO.File]::WriteAllText("C:\Many\Shot $i.txt", "x") }
  Keys "^+n" 1200; Keys "Older{ENTER}" 1200; Check (Test-Path "$work\Older") "a folder is made before"; Keys "^t" 900; Keys "^l" 400; Keys "C:\Many{ENTER}" 2500; Keys "^a" 300; Keys "{DEL}" 700; Keys "^z" 600; Shot "undo-waits"
  Check (Until { (Get-ChildItem C:\Many -File).Count -lt 3000 } 60) "3,000 files are on their way"; Check (Until { (Get-ChildItem C:\Many -File).Count -eq 3000 } 120) "Ctrl+Z while they were being deleted brings all of them back"; Check (Test-Path "$work\Older") "and leaves the older step alone"; Start-Sleep 2; Shot "undo-waited"; Keys "^w" 900
  # Looked at at the side, and then deleted, renamed or moved while it shows.
  Keys "%p" 900; foreach ($f in @("letter", "Letter.rtf"), @("report", "Report.pdf"), @("poster", "Poster A2.png"), @("brief", "Brief.txt")) {
    Keys "{ESC}" 200; Keys $f[0] 2500; Shot "side-$($f[0])"; Keys "{F2}" 400; Keys "^{HOME}" 100; Keys "My " 100; Keys "{ENTER}" 1500; Check (Until { Test-Path "$work\My $($f[1])" } 6) "renamed while it is shown: $($f[1])"
    Start-Sleep 1; Keys "{DEL}" 1500; Check (Until { -not (Test-Path "$work\My $($f[1])") } 6) "and deleted while it is shown"; Keys "^z" 2500; Check (Test-Path "$work\My $($f[1])") "Ctrl+Z brings it back"
    Keys "^z" 1800; Check (Test-Path "$work\$($f[1])") "and gives it its old name"; Shot "side-$($f[0])-after"
  }
  Alive "after previews"; Keys "%p" 700
  # New, typed, opened, up again.
  Keys "{ESC}"; Keys "^+n" 1500; Keys "Spring" 200; Keys "{ENTER}" 1200; Check (Test-Path "$work\Spring") "a new folder with its name"; Keys "{ENTER}" 1500; Check ((Title) -like "Spring*") "Enter opens it: $(Title)"; Shot "empty-folder"
  Keys "%{UP}" 1200; Check ((Title) -like "Studio*") "and up again"; Keys "{DEL}" 1500; Check (-not (Test-Path "$work\Spring")) "with it still chosen, so that Delete takes it"
  # Copies beside their originals.
  Keys "cups" 700; Keys "^c" 400; Keys "^v" 1500; Check (@(Get-ChildItem $work -Filter "Cups*").Count -eq 2) "a copy beside its original: $((Get-ChildItem $work -Filter 'Cups*').Name -join ', ')"; Keys "^z" 1800; Check (@(Get-ChildItem $work -Filter "Cups*").Count -eq 1) "undone"
  # Several renamed at once.
  1..5 | ForEach-Object { Set-Content "$work\Exports\shot $_.txt" $_ }; Keys "^l" 300; Keys "$work\Exports{ENTER}" 1500; Keys "^a" 300; Keys "{F2}" 700; Shot "rename-many"; Keys "^a" 100; Keys "Film" 100; Keys "{ENTER}" 1800; Shot "renamed-many"
  "        now: $((Get-ChildItem "$work\Exports").Name -join ', ')"; Check (@(Get-ChildItem "$work\Exports" -Filter "Film*").Count -eq 5) "all five are renamed"; Keys "^z" 1800; Check (@(Get-ChildItem "$work\Exports" -Filter "shot*").Count -eq 5) "and undone in one step"
  # The open folder goes away under it.
  Remove-Item "$work\Exports" -Recurse -Force; Start-Sleep 2; Shot "folder-gone"; Alive "with its folder gone"; Keys "%{UP}" 1200; Check ((Title) -like "Studio*") "and the way up is there: $(Title)"
  # Many files.
  New-Item -ItemType Directory -Force "$other\Many" | Out-Null; foreach ($i in 1..6000) { [IO.File]::WriteAllText("$other\Many\picture $i.txt", "$i") }
  Keys "^l" 300; Keys "$other\Many{ENTER}" 1800; Keys "{END}" 900; Shot "many-end"; Keys "^+2" 1200; Shot "many-icons"; Keys "{HOME}" 900; Keys "^a" 600; Shot "many-chosen"; Alive "with 6000 files"
  Keys "{ESC}" 300; Keys "^f" 400; Keys "599" 1800; Shot "many-found"; Keys "{ESC}" 500; Keys "{ESC}" 500; Alive "after a search"
  # An address that is not there, and one with a file.
  Keys "^l" 300; Keys "C:\No such place{ENTER}" 1800; Shot "wrong-address"; Keys "{ESC}" 400; Keys "^l" 300; Keys "$work\Brief.txt{ENTER}" 1800; Shot "address-of-a-file"
}

if ($Part -eq "looks" -or $Part -eq "arabic") {
  $also = if ($Part -eq "arabic") { @("language=ar") } else { @() }
  $style = if ($Part -eq "arabic") { "Mac" } else { "Windows" }
  # x from the edge where reading begins
  function X($x) { if ($Part -eq "arabic") { 1010 - $x } else { $x } }
  Open (@("kit_style=$style", "kit_style_dark=0", $details) + $also); Shot "details"
  Right (X 420) 230; Shot "menu-file"; Keys "{ESC}" 500; Right (X 420) 600; Shot "menu-empty"; Keys "{ESC}" 500; Right (X 90) 245; Shot "menu-side"; Keys "{ESC}" 500; Right (X 120) 25; Shot "menu-tab"; Keys "{ESC}" 500
  foreach ($k in "^+2", "^+8") { Keys $k 1200; Shot "view$($k[-1])" }; Keys "^+6" 700
  # The tools above, one by one, with the keys: the ring is seen as well.
  Keys "{TAB}{TAB}" 500; Shot "ring"; Keys "{ESC}" 300
  Keys "^," 1500; foreach ($i in 1..5) { Shot "settings-$i"; Point (X 850) 500; foreach ($j in 1..20) { [M]::mouse_event(0x800, 0, 0, -120, 0); Start-Sleep -Milliseconds 25 }; Start-Sleep -Milliseconds 700; Shot "settings-$i-end"
    # The next page: its name in the row, reached by Tab and the arrow.
    foreach ($j in 1..20) { [M]::mouse_event(0x800, 0, 0, 120, 0); Start-Sleep -Milliseconds 25 }; if ($i -eq 1) { Keys "{TAB}" 200 }; Keys $(if ($Part -eq "arabic") { "{LEFT}" } else { "{RIGHT}" }) 200; Keys "{ENTER}" 900 }
  Keys "{ESC}" 400; Keys "{ESC}" 900
  Keys "poster" 900; Keys " " 1800; Shot "look"; Keys "{ESC}" 700; Keys "report" 900; Keys " " 2500; Shot "look-pdf"; Keys "{ESC}" 700; Keys "brief" 900; Keys " " 1800; Shot "look-text"; Keys "{ESC}" 700; Keys "clients" 900; Keys " " 1800; Shot "look-folder"; Keys "{ESC}" 700
  Keys "%{ENTER}" 1800; Shot "properties"; Keys "{ESC}" 700
  Keys "^l" 300; Keys "{ESC}" 300; Keys "^f" 400; Keys "p" 1800; Shot "search"; Keys "{ESC}" 400; Keys "{ESC}" 400
  # Drawings, and pictures that are none.
  [IO.File]::WriteAllText("$work\Mark.svg", '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 80"><defs><style>.a{fill:#c25b2a}.b{fill:none;stroke:#222;stroke-width:6}</style></defs><path class="a" d="M10 70Q60-20 110 70Z"/><circle class="b" cx="145" cy="40" r="22"/><text x="176" y="50" font-size="22">DUNE</text></svg>')
  [IO.File]::WriteAllText("$work\White mark.svg", '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path fill="#fff" d="M2 20Q12-8 22 20Z"/></svg>')
  [IO.File]::WriteAllText("$work\Lost.png", "no picture at all"); [IO.File]::WriteAllText("$work\Void.jpg", ""); [IO.File]::WriteAllText("$work\Torn.svg", "<svg"); Start-Sleep 2
  foreach ($n in "mark", "white", "lost", "void", "torn") { Keys $n 2500; Keys " " 2500; Shot "look-$n"; if ($n -eq "mark") { Start-Sleep 6; Shot "look-mark-later" }; Keys "{ESC}" 700 }
  Keys "^+2" 1500; Keys "mark" 2500; Shot "drawings"; Keys "^+6" 700; Get-Content "$env:TEMP\kept-play.txt" -ErrorAction SilentlyContinue | ForEach-Object { "NOTE $_" }
  Open (@("kit_style=$style", "kit_style_dark=0", $details) + $also) "::pc"; Shot "this-pc"; Right (X 420) 180; Shot "menu-disk"; Keys "{ESC}" 500
  foreach ($s in "Liquid Glass", "Frosted", "Kashkool", "Linux", "Aero", "Clear") { Open (@("kit_style=$s", "kit_style_dark=$(if ($s -in 'Aero', 'Kashkool') { 0 } else { 1 })", "view=96`t0`t0`t0") + $also); Keys "cups" 700; Keys "%p" 1500; Shot "style-$($s.ToLower().Replace(' ', '-'))"; Keys "%p" 500; Right (X 420) 600; Shot "style-$($s.ToLower().Replace(' ', '-'))-menu"; Keys "{ESC}" 400 }
  Alive "at the end"
}
if ($Part -eq "large") {
  # The largest text, dark, in both languages: every window and menu again, where words run out of room first.
  foreach ($l in "", "ar") {
    function X($x) { if ($l) { 1010 - $x } else { $x } }; $t = if ($l) { "ar" } else { "en" }; $also = @("kit_style=Windows", "kit_style_dark=1", "text=150", "language=$(if ($l) { 'ar' } else { 'en' })", $details)
    Open $also; Shot "$t-details"; Right (X 520) 330; Shot "$t-menu-file"; Keys "{ESC}" 500; Right (X 520) 620; Shot "$t-menu-empty"; Keys "{ESC}" 400
    Keys "^," 1500; Shot "$t-settings"; foreach ($i in 1..4) { if ($i -eq 1) { Keys "{TAB}" 200 }; Keys $(if ($l) { "{LEFT}" } else { "{RIGHT}" }) 200; Keys "{ENTER}" 900; Shot "$t-settings-$($i + 1)" }; Keys "{ESC}" 400; Keys "{ESC}" 700
    Keys "clients" 900; Keys "%{ENTER}" 1800; Shot "$t-properties"; Keys "{ESC}" 600; Keys "poster" 1200; Keys "{F2}" 600; Shot "$t-rename"; Keys "{ESC}" 500; Keys "+{DEL}" 1500; Shot "$t-delete-for-good"; Keys "{ESC}" 700; Keys "{ESC}" 700; Check (Test-Path "$work\Poster A2.png") "Esc deletes nothing"
    Paste "$other\Clients\New one.txt"; Paste "$other\Clients\New one.txt"; Shot "$t-replace"; Keys "{ESC}" 700; Keys "{ESC}" 700
    Keys "%p" 1200; Keys "cups" 1500; Shot "$t-side"; Keys "%p" 700; Keys "^+2" 1200; Shot "$t-icons"; Keys "^+6" 700
    [M]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, 560, 620, 0x14) | Out-Null; Start-Sleep 1; Shot "$t-narrow"; Keys "^," 1500; Shot "$t-narrow-settings"; Keys "{ESC}" 700; Alive "$t large"
    Open $also "::pc"; Shot "$t-pc"
    Open $also "shell:RecycleBinFolder"; Shot "$t-bin"
    Remove-Item "$work\New one*.txt" -ErrorAction SilentlyContinue
  }
}
"$fails failed"; exit 0
