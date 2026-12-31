# The update a person really gets: the last version that went out is installed and in use, with settings of one's
# own and a folder open. Then the new version is offered, from a server on this machine, the way the hourly task
# fetches it. The program must carry on by itself as the new version, with the same folder open and every setting kept.
param([string]$Setup, [string]$New)
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Shot($name) {
  $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $b = New-Object Drawing.Bitmap $s.Width, $s.Height
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
  "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
function Run($file, $with) { $p = Start-Process $file $with -PassThru; $p.Handle | Out-Null; if (-not $p.WaitForExit(90000)) { $p.Kill(); return -1 }; $p.ExitCode }
$home_ = "$env:ProgramFiles\Kept"; $own = "$env:LOCALAPPDATA\Kept"
function Mine { @(Get-Process Kept -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$home_\Kept.exe" }) }

# ---- the last version that went out
New-Item -ItemType Directory -Force last, offered | Out-Null
$from = "https://github.com/zBashar/Kept/releases/download/test"
Invoke-WebRequest "$from/Kept-Setup.exe" -OutFile last\Kept-Setup.exe -UseBasicParsing
Check ((Run "$PWD\last\Kept-Setup.exe" "/quiet") -eq 0) "the last version out installs"
Start-Sleep 3; Mine | Stop-Process -Force; Start-Sleep 1

# ---- in use: a look of one's own, a pinned folder, and a folder open
New-Item -ItemType Directory -Force $own, C:\Mine\Projects | Out-Null
$had = @(Get-Content "$own\settings.txt" -ErrorAction SilentlyContinue | Where-Object { $_ -notmatch "^(style|dark|pin|seen)=" })
[IO.File]::WriteAllLines("$own\settings.txt", [string[]]($had + @("style=1", "dark=1", "seen=1", "pin=C:\Mine\Projects")))
# It looks for the new file every 45 seconds here, in place of every half hour.
$env:KEPT_CHECK_SECONDS = "45"; $env:KEPT_TRACE = "1"
# These checks run as an administrator, who may write everywhere. A person's Kept may not write into Program Files,
# and that is how it knows it was installed: so the folder is shut to it here, and opened only for the updater.
$me = [Security.Principal.WindowsIdentity]::GetCurrent().Name
function Shut { icacls $home_ /deny "${me}:(OI)(CI)(WD,AD,WEA,WA)" | Out-Null }
function Unshut { icacls $home_ /remove:d $me /t | Out-Null }
Shut
$first = Start-Process "$home_\Kept.exe" "C:\Mine\Projects" -PassThru; Start-Sleep 8; $first.Refresh()
"before: $($first.MainWindowTitle), file version $((Get-Item "$home_\Kept.exe").VersionInfo.FileVersion)"; Shot "update-before"
$was = (Get-FileHash "$home_\Kept.exe").Hash

# ---- the new version is offered
Copy-Item $Setup offered\Kept-Setup.exe
$hash = (Get-FileHash offered\Kept-Setup.exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PWD\offered\kept-setup.json", "{`"version`":`"99.0.0`",`"sha256`":`"$hash`"}")
$server = Start-Process python "-m http.server 8124 --bind 127.0.0.1 --directory offered" -PassThru -WindowStyle Hidden; Start-Sleep 4
$env:SETUP_RELEASES = "http://127.0.0.1:8124"
Unshut; $r = Run "$home_\Uninstall.exe" "/update"; Shut
Check ($r -eq 10) "the new version is fetched and put in place while the program is in use, its window open ($r)"
Check ((Get-FileHash "$home_\Kept.exe").Hash -eq (Get-FileHash $New).Hash -and (Get-FileHash $New).Hash -ne $was) "the program file is the new one"
# The program in use waits until nobody has touched the PC for three minutes, then carries on as the new version.
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Idle {
  [StructLayout(LayoutKind.Sequential)] struct LII { public uint size; public uint time; }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LII l);
  public static int Seconds() { var l = new LII(); l.size = 8; GetLastInputInfo(ref l); return (int)(((uint)Environment.TickCount - l.time) / 1000); }
}
"@
$took = 0
foreach ($n in 1..150) { if ($first.HasExited) { break }; Start-Sleep 2; $took += 2; if ($took % 60 -eq 0) { "waiting $took s; this PC says it was last touched $([Idle]::Seconds()) s ago" } }
Start-Sleep 8
$now = Mine | Where-Object { $_.Id -ne $first.Id } | Sort-Object StartTime | Select-Object -Last 1
Check ($first.HasExited -and $null -ne $now) "with its window open and nobody at the PC, version 220 carries on by itself as the new version (after $took seconds)"
$title = ""; foreach ($n in 1..10) { $w = Mine | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1; if ($w) { $title = $w.MainWindowTitle; break }; Start-Sleep 1 }
"after the update from 220 the window shows: '$title'"
"settings say: " + ((Get-Content "$own\settings.txt" | Where-Object { $_ -match "^(tab|current)=" }) -join " | ")
"running: " + ((Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join " | ")
"starts: " + ((Get-Content "$env:TEMP\kept-starts.txt" -ErrorAction SilentlyContinue) -join " | ")
# Once more, from the new version on: its file is swapped the way the updater swaps it, window open, nobody there.
$second = Mine | Sort-Object StartTime | Select-Object -Last 1
Start-Process "$home_\Kept.exe" "C:\Mine\Projects"; Start-Sleep 6
# And a second window: it comes back too.
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class All {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  public static string Titles() { var l = new List<string>(); EnumWindows((h, x) => { var s = new StringBuilder(300); GetClassNameW(h, s, 300); if (s.ToString() == "KeptWindow" && IsWindowVisible(h)) { GetWindowTextW(h, s, 300); l.Add(s.ToString()); } return true; }, IntPtr.Zero); l.Sort(); return String.Join(", ", l); }
}
"@
Start-Process "$home_\Kept.exe" "--window C:\Mine"; Start-Sleep 4; $had = [All]::Titles(); "windows before: $had"
Start-Process "$home_\Kept.exe" "C:\Mine\Projects"; Start-Sleep 4; $had = [All]::Titles(); "windows before: $had"
Unshut; Rename-Item "$home_\Kept.exe" "Kept.exe.old77"; Copy-Item $New "$home_\Kept.exe"; (Get-Item "$home_\Kept.exe").LastWriteTime = Get-Date; Shut
$took = 0; foreach ($n in 1..120) { if ($second.HasExited) { break }; Start-Sleep 2; $took += 2 }
Start-Sleep 8; $title = (Mine | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowTitle
"starts: " + ((Get-Content "$env:TEMP\kept-starts.txt" -ErrorAction SilentlyContinue) -join " | ")
"quiet: $(Get-Content "$env:TEMP\kept-quiet.txt" -ErrorAction SilentlyContinue)"
Check ($second.HasExited -and $title -eq "Projects - Kept") "the new version, updated again with its window open, carries on by itself with the same folder open (after $took seconds; '$title')"
Check ([All]::Titles() -eq $had) "and every window that was open is open again ('$([All]::Titles())')"
"now running: file version $((Get-Item "$home_\Kept.exe").VersionInfo.FileVersion)"
$kept = Get-Content "$own\settings.txt"
Check (($kept -contains "kit_style=Mac") -and ($kept -contains "kit_style_dark=1") -and ($kept -contains "pin=C:\Mine\Projects")) "and the look and the pinned folder are as they were"
Shot "update-after"
$server.Kill(); Mine | Stop-Process -Force; Unshut
"$fails failed"
if ($fails) { exit 1 }
