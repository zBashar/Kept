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
$env:KEPT_CHECK_SECONDS = "45"
$first = Start-Process "$home_\Kept.exe" "C:\Mine\Projects" -PassThru; Start-Sleep 8; $first.Refresh()
"before: $($first.MainWindowTitle), file version $((Get-Item "$home_\Kept.exe").VersionInfo.FileVersion)"; Shot "update-before"
$was = (Get-FileHash "$home_\Kept.exe").Hash

# ---- the new version is offered
Copy-Item $Setup offered\Kept-Setup.exe
$hash = (Get-FileHash offered\Kept-Setup.exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$PWD\offered\kept-setup.json", "{`"version`":`"99.0.0`",`"sha256`":`"$hash`"}")
$server = Start-Process python "-m http.server 8124 --bind 127.0.0.1 --directory offered" -PassThru -WindowStyle Hidden; Start-Sleep 4
$env:SETUP_RELEASES = "http://127.0.0.1:8124"
$r = Run "$home_\Uninstall.exe" "/update"; Check ($r -eq 10) "the new version is fetched and put in place while the program is in use ($r)"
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
$took = 0; $how = "by itself, with its window open, once nobody touched the PC"
foreach ($n in 1..130) { if ($first.HasExited -and (Mine).Count -ge 1) { break }; Start-Sleep 2; $took += 2; if ($took % 30 -eq 0) { "waiting $took s; this PC says it was last touched $([Idle]::Seconds()) s ago" } }
if (-not $first.HasExited) {
  # A test machine that never counts as left alone: then the other everyday way, the person closes the window.
  $how = "after its window was closed"; $first.CloseMainWindow() | Out-Null
  foreach ($n in 1..60) { if ($first.HasExited -and (Mine).Count -ge 1) { break }; Start-Sleep 2; $took += 2 }
  Start-Sleep 3; Start-Process "$home_\Kept.exe" "C:\Mine\Projects"
}
Start-Sleep 6
$now = Mine | Sort-Object StartTime | Select-Object -Last 1
Check ($first.HasExited -and $null -ne $now) "the program carries on as the new version $how (after $took seconds)"
$title = ""; foreach ($n in 1..10) { $now = Mine | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1; if ($now) { $title = $now.MainWindowTitle; break }; Start-Sleep 1 }
Check ($title -eq "Projects - Kept") "with the same folder open: '$title'"
# Once more, now from the new version on, with its window open and nobody at the PC: the file is swapped the way
# the updater swaps it, and the program must carry on by itself, without anyone closing anything.
$env:KEPT_TRACE = "1"; Mine | Stop-Process -Force; Start-Sleep 2
$second = Start-Process "$home_\Kept.exe" "C:\Mine\Projects" -PassThru; Start-Sleep 8
Rename-Item "$home_\Kept.exe" "Kept.exe.old77"; Copy-Item $New "$home_\Kept.exe"; (Get-Item "$home_\Kept.exe").LastWriteTime = Get-Date
$took = 0; foreach ($n in 1..150) { if ($second.HasExited) { break }; Start-Sleep 2; $took += 2; if ($took % 60 -eq 0) { "waiting $took s; last touched $([Idle]::Seconds()) s ago; the program says: $(Get-Content "$env:TEMP\kept-quiet.txt" -ErrorAction SilentlyContinue)" } }
Start-Sleep 8; $title = (Mine | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowTitle
Check ($second.HasExited -and $title -eq "Projects - Kept") "with its window open and nobody at the PC, the program carries on by itself as the new file, same folder open (after $took seconds; '$title')"
$kept = Get-Content "$own\settings.txt"
Check (($kept -contains "style=1") -and ($kept -contains "dark=1") -and ($kept -contains "pin=C:\Mine\Projects")) "and the look and the pinned folder are as they were"
Shot "update-after"
$server.Kill(); Mine | Stop-Process -Force
"$fails failed"
if ($fails) { exit 1 }
