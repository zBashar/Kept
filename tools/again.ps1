# Only one thing, many times over: a browser saves a page through Kept under the name of a file that is there already.
# Windows has to ask before the file is replaced. Every round writes down what became of the file, when the question
# came, and which windows there were. Runs only when a commit asks for it with [again].
param([string]$Exe = ".\Kept.exe", [int]$Rounds = 20, [int]$Load = 0)
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class A {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] static extern bool GetLayeredWindowAttributes(IntPtr h, out uint key, out byte alpha, out uint flags);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  public static string Title(IntPtr h) { var s = new StringBuilder(300); GetWindowText(h, s, 300); return s.ToString(); }
  public static string Kind(IntPtr h) { var s = new StringBuilder(64); GetClassName(h, s, 64); return s.ToString(); }
  // The dialogs of Windows and the windows of Kept: title, shown or not, how see-through, where.
  // Windows that were there before a round are left out.
  public static HashSet<IntPtr> Old = new HashSet<IntPtr>();
  public static void Before() { Old.Clear(); EnumWindows((h, l) => { if (Kind(h) == "#32770") Old.Add(h); return true; }, IntPtr.Zero); }
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  // Presses a button of every dialog with this title: 7 is No, 2 is Cancel.
  public static int Press(string title, int button) { int n = 0; EnumWindows((h, l) => { if (Kind(h) == "#32770" && IsWindowVisible(h) && Title(h) == title) { PostMessage(h, 0x111, (IntPtr)button, IntPtr.Zero); n++; } return true; }, IntPtr.Zero); return n; }
  public static string[] Look() {
    var all = new List<string>();
    EnumWindows((h, l) => { var k = Kind(h); if (!Old.Contains(h) && (k == "#32770" || k == "KeptWindow") && IsWindowVisible(h)) {
      uint key, flags; byte alpha = 255; if (!GetLayeredWindowAttributes(h, out key, out alpha, out flags)) alpha = 255;
      var r = new int[4]; GetWindowRect(h, r); all.Add(k + " [" + Title(h) + "] alpha " + alpha + " at " + r[0] + "," + r[1]); } return true; }, IntPtr.Zero);
    return all.ToArray();
  }
}
"@
[A]::SetProcessDPIAware() | Out-Null
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Front($h) { $shell = New-Object -ComObject WScript.Shell; $id = (Get-Process | Where-Object { $_.MainWindowHandle -eq $h } | Select-Object -First 1).Id; if ($id) { $shell.AppActivate($id) | Out-Null }; [A]::SetForegroundWindow($h) | Out-Null; Start-Sleep -Milliseconds 300 }
function Shot($name) { $b = New-Object Drawing.Bitmap 1024, 720; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $name " + [Convert]::ToBase64String($m.ToArray()) }
function InFront { $h = [A]::GetForegroundWindow(); "$([A]::Kind($h)) [$([A]::Title($h))]" }
function Asks { @([A]::Look() | Where-Object { $_ -like "#32770 ?Confirm Save As?*" }) }
$log = "$env:TEMP\kept-dialogs.txt"
$work = "C:\Work"; $to = "$work\saved here"; New-Item -ItemType Directory -Force $to | Out-Null
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Kept" | Out-Null; Add-Content "$env:LOCALAPPDATA\Kept\settings.txt" "dialogs=1"
[IO.File]::WriteAllText("$work\page.html", "<html><head><meta charset='utf-8'><title>Page</title></head><body>new words</body></html>", [Text.Encoding]::UTF8)
$env:KEPT_TRACE = "1"; Start-Process $Exe "`"$work`""; Start-Sleep 6
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
# A new browser for every round: its first question takes longest, and so does a busy PC (-Load busy programs).
function Browser {
  Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep 2
  Start-Process $edge "--no-first-run --no-default-browser-check --hide-crash-restore-bubble --user-data-dir=`"$env:TEMP\edge-again`" `"$work\page.html`""; Start-Sleep 6
  $script:bw = 0; foreach ($try in 1..30) { $script:bw = (Get-Process msedge -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle; if ($script:bw) { break }; Start-Sleep 1 }
  [A]::MoveWindow($script:bw, 20, 10, 985, 690, $true) | Out-Null; Start-Sleep 1
}
function Ask-To-Save($name) {
  foreach ($try in 1..10) { Front $bw; if ([A]::GetForegroundWindow() -eq $bw) { break }; Start-Sleep 1 }
  Keys "^s" 1000; foreach ($n in 1..100) { if ((InFront) -like "KeptWindow*") { break }; Start-Sleep -Milliseconds 200 }; Start-Sleep 2
  $script:begin = InFront; Keys "^a" 300; Keys $name 500; Keys "^l" 800; Keys $to 500; Keys "{ENTER}" 2500; $script:before = InFront
}
foreach ($n in 1..$Load) { if ($Load) { Start-Process pwsh "-NoProfile -Command while (1) {}" -WindowStyle Hidden } }
$file = "$to\named in kept.html"; $sum = @{}
foreach ($round in 1..$Rounds) {
  Get-ChildItem $to | Remove-Item -Recurse -Force; Browser
  # First under a new name, as in the check that failed once: the browser's list of what it saved is then in sight.
  Ask-To-Save "named in kept"; Keys "^s" 1000; foreach ($n in 1..20) { if (Test-Path $file) { break }; Start-Sleep 1 }; $first = Test-Path $file; Start-Sleep 3
  [IO.File]::WriteAllText($file, "the work of someone, round $round"); $was = Get-Content $file -Raw
  $lines = @(Get-Content $log -ErrorAction SilentlyContinue).Count; [A]::Before()
  Ask-To-Save "named in kept"; if ($round -eq 1) { Shot "round-1-before" }
  $w = [Diagnostics.Stopwatch]::StartNew(); [Windows.Forms.SendKeys]::SendWait("^s")
  # Looked at ten times a second for 45 seconds, or until a second after the question came.
  $asked = -1; $changed = -1; $seen = @()
  while ($w.ElapsedMilliseconds -lt 45000) {
    $now = "$([A]::Look() -join ' | ') || front $(InFront)"; if ($now -ne $seen[-1]) { $seen += $now; "  $round at $($w.ElapsedMilliseconds) ms: $now" }
    if ($asked -lt 0 -and (Asks)) { $asked = $w.ElapsedMilliseconds }
    if ($changed -lt 0 -and (Get-Content $file -Raw -ErrorAction SilentlyContinue) -ne $was) { $changed = $w.ElapsedMilliseconds }
    if ($asked -ge 0 -and $w.ElapsedMilliseconds -gt $asked + 2500) { break }
    Start-Sleep -Milliseconds 100
  }
  $sight = @(Asks | Where-Object { $_ -match "alpha 255 at (-?\d+),(-?\d+)" -and [int]$Matches[1] -gt -100 -and [int]$Matches[2] -gt -100 }).Count -gt 0
  $what = if (-not $first) { "not tried: the browser did not come forward" } elseif ($asked -ge 0 -and $sight -and $changed -lt 0) { if ($asked -le 5000) { "asked" } else { "asked late" } } elseif ($changed -ge 0) { "REPLACED WITHOUT ASKING" } elseif ($asked -ge 0) { "asked out of sight" } else { "nothing asked, file untouched" }
  $sum[$what]++
  "ROUND ${round}: $what (saved before $first, question after $asked ms, in sight $sight, file changed after $changed ms; began [$begin], before saving [$before]; folder: $((Get-ChildItem $to).Name -join ', '))"
  if ($what -ne "asked") { Shot "round-$round"; Get-Content $log | Select-Object -Skip $lines | ForEach-Object { "TRACE $_" } }
  "  $round keyboard at the end: $(InFront)"
  # No to the question, then Cancel.
  [A]::Press("Confirm Save As", 7) | Out-Null; Start-Sleep 2; [A]::Press("Save As", 2) | Out-Null; Start-Sleep 1
  if ((Get-Content $file -Raw -ErrorAction SilentlyContinue) -ne $was -and $changed -lt 0) { "  $round the file was changed after No"; $sum["changed after No"]++ }
}
"SUM of $Rounds rounds"; $sum.GetEnumerator() | ForEach-Object { "SUM $($_.Value) $($_.Key)" }
