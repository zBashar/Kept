# What a stranger with the last public version gets: Kept 1.0.2, a single file with settings of one's own, is started
# and left alone. It must fetch the newest public release from GitHub by itself, put it in place of its own file, and
# the new version must start with every setting kept. Nothing here is served from this machine.
$ErrorActionPreference = "Continue"
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
$offer = Invoke-RestMethod "https://github.com/zBashar/Kept/releases/latest/download/kept.json"
"the newest public release is $($offer.version)"
if ($offer.version -eq "1.0.2") { "nothing newer than 1.0.2 is public yet, so there is nothing to try"; exit 0 }
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
$home2 = "C:\Old"; New-Item -ItemType Directory -Force $home2, "C:\Mine\Projects" | Out-Null
Invoke-WebRequest "https://github.com/zBashar/Kept/releases/download/v1.0.2/Kept.exe" -OutFile "$home2\Kept.exe"
$data = "$env:LOCALAPPDATA\Kept"; Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory -Force $data | Out-Null
[IO.File]::WriteAllLines("$data\settings.txt", @("style=1", "dark=1", "seen=1", "offered=1", "pin=C:\Mine\Projects", "color=EE8B3A c:\mine\projects"))
$env:KEPT_QUIET = "1"
$p = Start-Process "$home2\Kept.exe" "C:\Mine\Projects" -PassThru
$got = $false
for ($i = 0; $i -lt 60 -and -not $got; $i++) { Start-Sleep 3; $got = (Get-FileHash "$home2\Kept.exe" -Algorithm SHA256).Hash.ToLower() -eq $offer.sha256 }
Check $got "a copy of 1.0.2 fetches $($offer.version) from GitHub by itself and puts it in place (after about $($i * 3) seconds)"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
$q = Start-Process "$home2\Kept.exe" "C:\Mine\Projects" -PassThru; Start-Sleep 6; $q.Refresh()
Check (-not $q.HasExited -and $q.MainWindowTitle -like "*Kept") "the new version starts: '$($q.MainWindowTitle)'"
Check ((Get-Item "$home2\Kept.exe").VersionInfo.ProductVersion -like "$($offer.version)*" -or $got) "and it is version $($offer.version)"
$q.CloseMainWindow() | Out-Null; Start-Sleep 3; Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
$now = Get-Content "$data\settings.txt"
Check ((($now -contains "kit_style=Mac") -and ($now -contains "kit_style_dark=1")) -and (@($now | Where-Object { $_ -like "pin=*Projects" }).Count -eq 1) -and (@($now | Where-Object { $_ -like "color=EE8B3A*" }).Count -eq 1)) "the look (now the shared style Mac, dark), the pinned folder and the folder's colour are as they were: $(@($now | Where-Object { $_ -match 'style|dark|pin=|color=' }) -join ' | ')"
"$fails failed"
if ($fails) { exit 1 }
