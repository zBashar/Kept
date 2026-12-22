# Updates a copy of the program from a server on this machine: a newer version, a damaged one, and none.
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force served, installed | Out-Null
Copy-Item build\Kept.exe served\Kept.exe; [IO.File]::AppendAllText("$PWD\served\Kept.exe", "newer")
$hash = (Get-FileHash served\Kept.exe -Algorithm SHA256).Hash.ToLower()
$server = Start-Process python "-m http.server 8123 --bind 127.0.0.1 --directory served" -PassThru -WindowStyle Hidden
Start-Sleep 3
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
if ($bad) { exit 1 }
