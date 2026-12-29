# Updates a copy of the program from a server on this machine: a newer version, a damaged one, and none.
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force served, installed | Out-Null
Copy-Item build\Kept.exe served\Kept.exe; [IO.File]::AppendAllText("$PWD\served\Kept.exe", "newer")
$hash = (Get-FileHash served\Kept.exe -Algorithm SHA256).Hash.ToLower()
$server = Start-Process python "-m http.server 8123 --bind 127.0.0.1 --directory served" -PassThru -WindowStyle Hidden
foreach ($n in 1..60) { try { Invoke-WebRequest http://127.0.0.1:8123/ -UseBasicParsing -TimeoutSec 2 | Out-Null; break } catch { Start-Sleep 1 } } # a busy machine needs its time to bring the server up
function Offer($version, $sha) { [IO.File]::WriteAllText("$PWD\served\kept.json", "{`"version`":`"$version`",`"sha256`":`"$sha`"}") }
function Try-Update { Copy-Item build\Kept.exe installed\Kept.exe -Force; build\tests.exe update http://127.0.0.1:8123 "$PWD\installed\Kept.exe" 0.1.0-test.5 }
$bad = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:bad++ } }
function Same { (Get-FileHash installed\Kept.exe).Hash.ToLower() }
Offer "0.1.0-test.6" $hash; $r = Try-Update; Check (($r -like "1 *") -and (Same) -eq $hash) "a newer version replaces the old one ($r)"
Offer "0.1.0-test.7" ("0" * 64); $r = Try-Update; Check (($r -like "3 *") -and (Same) -ne $hash) "a damaged one is refused ($r)"
Offer "0.1.0-test.5" $hash; $r = Try-Update; Check (($r -like "0 *") -and (Same) -ne $hash) "the same version changes nothing ($r)"
$server.Kill()
$r = Try-Update; Check ($r -like "2 *") "no server, no harm ($r)"
# A copy that lives where it cannot write, as after the installer: when its file is replaced, it starts again by itself.
$place = "$PWD\program files"; New-Item -ItemType Directory -Force $place | Out-Null
Copy-Item build\Kept.exe "$place\Kept.exe"
$me = [Security.Principal.WindowsIdentity]::GetCurrent().Name
function Shut { icacls $place /deny "${me}:(OI)(CI)(WD,AD,WEA,WA)" | Out-Null }
function Unshut { icacls $place /remove:d $me /t | Out-Null }
Shut
$env:KEPT_CHECK_SECONDS = "4"; $env:KEPT_FOLDER = "$PWD\own settings"
$first = Start-Process "$place\Kept.exe" "--wait" -PassThru; Start-Sleep 10
Check (-not $first.HasExited) "a copy that cannot write beside itself runs and waits"
Unshut; Rename-Item "$place\Kept.exe" "Kept.exe.old1"; Copy-Item served\Kept.exe "$place\Kept.exe"; Shut
foreach ($n in 1..40) { if ($first.HasExited) { break }; Start-Sleep 1 }
Start-Sleep 4
"seen: " + ((Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | ForEach-Object { "$($_.ProcessId) [$($_.ExecutablePath)] $($_.CommandLine)" }) -join " | ")
$now = @(Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | Where-Object { $_.ExecutablePath -eq "$place\Kept.exe" })
Check ($first.HasExited -and $now.Count -eq 1 -and $now[0].ProcessId -ne $first.Id) "when its file is replaced, as the installer's updater does, it starts again by itself (old one gone: $($first.HasExited), new ones: $($now.Count))"
Check (Test-Path "$place\Kept.exe.old1") "and it leaves the older file alone"
if ($now.Count -eq 0) { $again = Start-Process "$place\Kept.exe" "--wait" -PassThru; Start-Sleep 8; "started by hand: exited $($again.HasExited) code $($again.ExitCode)"; if (-not $again.HasExited) { $again.Kill() } }
$now | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }; Unshut
Remove-Item Env:KEPT_CHECK_SECONDS, Env:KEPT_FOLDER
if ($bad) { exit 1 }
