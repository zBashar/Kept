# Turns on "Use Kept in place of File Explorer" as a person would, opens folders in every way Windows knows, and turns it off.
param([string]$Exe = ".\Kept.exe")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class S {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern IntPtr ILCreateFromPath(string p);
  [DllImport("shell32.dll")] static extern int SHOpenFolderAndSelectItems(IntPtr folder, uint n, IntPtr[] items, uint f);
  [DllImport("ole32.dll")] static extern int CoInitialize(IntPtr p);
  public static void Reveal(string p) { CoInitialize(IntPtr.Zero); SHOpenFolderAndSelectItems(ILCreateFromPath(p), 0, null, 0); }
  public static List<KeyValuePair<IntPtr, string>> Of(string wanted) {
    var all = new List<KeyValuePair<IntPtr, string>>();
    EnumWindows((h, l) => { var c = new StringBuilder(64); GetClassName(h, c, 64);
      if (IsWindowVisible(h) && c.ToString() == wanted) { var t = new StringBuilder(300); GetWindowText(h, t, 300); all.Add(new KeyValuePair<IntPtr, string>(h, t.ToString())); } return true; }, IntPtr.Zero);
    return all;
  }
}
"@
[S]::SetProcessDPIAware() | Out-Null
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Titles($class) { [S]::Of($class) | ForEach-Object { $_.Value } }
function Until($seconds, $test) { $w = [Diagnostics.Stopwatch]::StartNew(); while ($w.Elapsed.TotalSeconds -lt $seconds) { if (& $test) { return $w.ElapsedMilliseconds }; Start-Sleep -Milliseconds 20 }; return -1 }
function Shot($name) {
  $b = New-Object Drawing.Bitmap 1024, 768; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
function Keys($k, $wait = 400) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Click($x, $y, $wait = 700) { [S]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 80; [S]::mouse_event(2,0,0,0,0); [S]::mouse_event(4,0,0,0,0); Start-Sleep -Milliseconds $wait }
function In-Kept($title, $what) {
  $t = Until 8 { (Titles "KeptWindow") -contains "$title - Kept" }
  Start-Sleep -Milliseconds 1500
  Check ($t -ge 0) "$what opens in Kept ($t ms; Kept: $((Titles 'KeptWindow') -join ', '))"
  $left = @(Titles "CabinetWClass").Count
  Check ($left -eq 0) "no window of File Explorer is left ($left)"
}
function Flip {
  $w = [S]::Of("KeptWindow")[0].Key; [S]::MoveWindow($w, 10, 10, 1000, 690, $true) | Out-Null; [S]::SetForegroundWindow($w) | Out-Null; Start-Sleep 1
  Click 100 32; Click 688 122 900; Shot "more-$args"
  Keys "{UP 5}"; Keys "{ENTER}" 2500; Shot "switched-$args"
}
$work = "C:\Switch"
New-Item -ItemType Directory -Force "$work\One", "$work\Two", "$work\Three", "$work\Four", "$work\Five", "$work\Six" | Out-Null
Set-Content "$work\Two\find me.txt" "x"; Set-Content "$work\Two\another.txt" "x"
$Exe = (Resolve-Path $Exe).Path
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
# Only the explorer is counted here, so the helper for the clipboard history stays off.
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Kept" | Out-Null; Add-Content "$env:LOCALAPPDATA\Kept\settings.txt" "clipboard=0"
$env:KEPT_TRACE = "1"
$p = Start-Process $Exe "`"$work`"" -PassThru; Start-Sleep 3
Flip on
$verb = { (Get-ItemProperty "HKCU:\Software\Classes\Directory\shell" -ErrorAction SilentlyContinue)."(default)" }
Check ((& $verb) -eq "kept") "the menu turns it on"
Start-Sleep 3; Check (@(Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | Where-Object { $_.CommandLine -like "*--start*" }).Count -eq 1) "and the helper that catches Windows + E runs with it"
# Looks the whole time at what can be seen of File Explorer's windows while Kept is in its place: nothing.
$eye = "$env:TEMP\kept-seen.txt"; $looks = Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "seen `"$eye`" CabinetWClass" -PassThru -WindowStyle Hidden
$ear = "$env:TEMP\kept-heard.txt"; $hears = Start-Process (Join-Path (Split-Path $Exe) "tests.exe") "heard `"$ear`" CabinetWClass" -PassThru -WindowStyle Hidden; Start-Sleep 1
Start-Process "$work\One"; In-Kept "One" "a folder opened by a program"
explorer.exe "$work\Three"; In-Kept "Three" "explorer.exe with a folder"
[S]::Reveal("$work\Two\find me.txt"); In-Kept "Two" "show in folder"; Shot "reveal"
explorer.exe /select,"$work\Two\another.txt"; Start-Sleep 3; Shot "select"
$before = @(Titles "KeptWindow").Count
[S]::keybd_event(0x5B,0,0,0); [S]::keybd_event(0x45,0,0,0); [S]::keybd_event(0x45,0,2,0); [S]::keybd_event(0x5B,0,2,0); Start-Sleep 3
Check (@(Titles "KeptWindow").Count -eq $before + 1 -and @(Titles "CabinetWClass").Count -eq 0) "Windows + E opens another window of Kept ($((Titles 'KeptWindow') -join ', '); explorer $((Titles 'CabinetWClass') -join ', '))"
Get-Content "$env:TEMP\kept-dialogs.txt" -ErrorAction SilentlyContinue | ForEach-Object { "TRACE $_" }
$hears | Stop-Process -Force -ErrorAction SilentlyContinue; Get-Content $ear -ErrorAction SilentlyContinue | Select-Object -First 60 | ForEach-Object { "HEARD $_" }
"SEEN of File Explorer"; Get-Content $eye | ForEach-Object { "SEEN $_" }; $looks | Stop-Process -Force -ErrorAction SilentlyContinue
# Its very first window is on the screen before Windows says that it was made, so that one shows for one or two pictures
# of the screen (about 20 ms) and is hidden then. More than that is a fault.
$shows = @(Get-Content $eye | Where-Object { $_ -like "*SHOWS*" }); $long = @(Get-Content $eye | Where-Object { $_ -match "seen ([\d.]+) ms" -and [double]$Matches[1] -gt 60 })
Check ($shows.Count -le 1 -and $long.Count -eq 0) "no window of File Explorer is to be seen but the very first, and that one for a moment ($($shows.Count), longer than 60 ms: $($long.Count))"
foreach ($w in [S]::Of("KeptWindow")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }; Start-Sleep 2
$main = @(Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | Where-Object { $_.CommandLine -notlike "*--start*" })
Check ($main.Count -eq 1) "Kept stays ready after its last window closes"
"memory while waiting " + [int]((Get-Process -Id $main[0].ProcessId).WorkingSet64 / 1MB) + " MB, private " + [int]((Get-Process -Id $main[0].ProcessId).PrivateMemorySize64 / 1MB) + " MB"
Start-Process "$work\Four"; In-Kept "Four" "a folder while Kept waits"
Get-Process Kept | Stop-Process -Force; Start-Sleep 1
Start-Process "$work\Five"; In-Kept "Five" "a folder while Kept is not running"
# Again and again, with Kept ended from outside each time in the middle of whatever it does: it has to come every time.
$missed = 0
foreach ($n in 1..12) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds (200 * ($n % 4) + 100)
  Start-Process "$work\Four"; $t = Until 8 { (Titles "KeptWindow") -contains "Four - Kept" }
  if ($t -lt 0) { $missed++; "MISSED $n; running: $((Get-CimInstance Win32_Process -Filter "Name='Kept.exe' or Name='opener.exe'" | ForEach-Object { "$($_.ProcessId) $($_.CommandLine)" }) -join ' | '); explorer: $((Titles 'CabinetWClass') -join ', ')" }
  foreach ($w in [S]::Of("CabinetWClass")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }
}
"starts: " + ((Get-Content "$env:TEMP\kept-starts.txt" -ErrorAction SilentlyContinue) -join " | ")
"crashes: " + ((Get-Content "$env:LOCALAPPDATA\Kept\crash.txt" -ErrorAction SilentlyContinue) -join " | ")
Check ($missed -eq 0) "a folder opens in Kept each of twelve times after Kept was ended ($missed missed)"
Start-Process "::{645FF040-5081-101B-9F08-00AA002F954E}"; Start-Sleep 6
Check (@(Titles "CabinetWClass").Count -eq 0 -and (Titles "KeptWindow") -contains "Recycle Bin - Kept") "the Recycle Bin opens in Kept too (Kept: $((Titles 'KeptWindow') -join ', '); explorer: $((Titles 'CabinetWClass') -join ', '))"
# A survey of the places that are not plain folders: where does each one open while Kept is in File Explorer's place?
Compress-Archive -Path "$work\One" -DestinationPath "$work\Packed.zip" -Force
New-SmbShare -Name "KeptShare" -Path "$work" -ErrorAction SilentlyContinue | Out-Null
foreach ($place in "shell:MyComputerFolder", "shell:RecycleBinFolder", "shell:NetworkPlacesFolder", "shell:Libraries", "shell:::{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}", "shell:Downloads", "shell:UsersFilesFolder", "shell:Desktop", "shell:ControlPanelFolder", "shell:AppsFolder", "shell:PrintersFolder", "$work\Packed.zip", "open:$work\Packed.zip", "\\localhost\KeptShare", "\\localhost", "$env:APPDATA\Microsoft\Windows\Libraries\Pictures.library-ms") {
  foreach ($w in [S]::Of("KeptWindow") + [S]::Of("CabinetWClass")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }; Start-Sleep 1
  if ($place -like "open:*") { Start-Process $place.Substring(5) } else { Start-Process explorer.exe "`"$place`"" }; Start-Sleep 6
  "PLACE $place -> Kept: $((Titles 'KeptWindow') -join ', ') | File Explorer: $((Titles 'CabinetWClass') -join ', ')"
}
foreach ($w in [S]::Of("KeptWindow") + [S]::Of("CabinetWClass")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }; Start-Sleep 1
Start-Process "$work\Five"; Start-Sleep 3
Flip off
Check ($null -eq (& $verb)) "the menu turns it off"
Start-Sleep 3; Check (@(Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | Where-Object { $_.CommandLine -like "*--start*" }).Count -eq 0) "and the helper for Windows + E ends, so the keys are Windows' own"
Check (-not (Test-Path "HKCU:\Software\Kept") -and -not (Test-Path "HKCU:\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}") -and -not (Test-Path "HKCU:\Software\Classes\Directory\shell\kept")) "nothing is left in the registry"
Start-Process "$work\Six"; $t = Until 8 { @(Titles "CabinetWClass").Count -eq 1 }
Check ($t -ge 0) "folders open in File Explorer again"
foreach ($w in [S]::Of("CabinetWClass")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }; Start-Sleep 1
Flip again
Get-Process Kept | Stop-Process -Force; Start-Sleep 1; Rename-Item $Exe "gone.exe"
Start-Process "$work\One"; $t = Until 8 { @(Titles "CabinetWClass").Count -eq 1 }
Check ($t -ge 0) "without Kept.exe a folder opens in File Explorer ($t ms)"
Check ($null -eq (& $verb)) "and the switch goes off by itself"
Rename-Item (Join-Path (Split-Path $Exe) "gone.exe") (Split-Path $Exe -Leaf)
foreach ($w in [S]::Of("CabinetWClass")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }; Start-Sleep 1
# A brand new copy, with no settings yet: it takes the place of File Explorer by itself, and its first screen shows the switch.
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Set-Content "$env:LOCALAPPDATA\Kept\settings.txt" "clipboard=0"; $quiet = $env:KEPT_QUIET; Remove-Item Env:KEPT_QUIET -ErrorAction SilentlyContinue
$p = Start-Process $Exe "`"$work`"" -PassThru; Start-Sleep 5; $env:KEPT_QUIET = $quiet
$w = [S]::Of("KeptWindow")[0].Key; [S]::MoveWindow($w, 10, 10, 1000, 690, $true) | Out-Null; [S]::SetForegroundWindow($w) | Out-Null; Start-Sleep 1; Shot "first-start"
Check ((& $verb) -eq "kept") "a brand new copy takes the place of File Explorer from its first start"
Start-Process "$work\Six"; In-Kept "Six" "a folder, right after the first start,"
# The Recycle Bin by name, as Dockt asks for it, with no Kept running.
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Start-Process $Exe "--bin"; $t = Until 10 { (Titles "KeptWindow") -contains "Recycle Bin - Kept" }
Check ($t -ge 0) "Kept.exe --bin opens the Recycle Bin ($t ms; $((Titles 'KeptWindow') -join ', '))"
foreach ($w in [S]::Of("KeptWindow")) { [S]::PostMessage($w.Key, 0x10, 0, 0) | Out-Null }; Start-Sleep 1
# The box in the installer: "Kept.exe --default on" or "off" does the switch without a window and is done within seconds,
# whether Kept runs or not, and however often it is asked.
function Default($word) { $d = Start-Process $Exe "--default $word" -PassThru; if (-not $d.WaitForExit(15000)) { $d.Kill(); return $false }; return $true }
$helper = { @(Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | Where-Object { $_.CommandLine -like "*--start*" }).Count }
Check ((Default off) -and $null -eq (& $verb)) "--default off, while Kept runs, gives folders back to File Explorer"
Start-Sleep 3; Check ((& $helper) -eq 0) "and the helper for Windows + E leaves ($(& $helper))"
Check ((Get-Content "$env:LOCALAPPDATA\Kept\settings.txt") -contains "chosen=1") "and the running Kept wrote it down"
Check ((Default on) -and (& $verb) -eq "kept") "--default on, while Kept runs, turns it on again"
Start-Process "$work\One"; In-Kept "One" "a folder after --default on"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Check ((Default off) -and $null -eq (& $verb)) "--default off without a running Kept"
Check ((Default off) -and $null -eq (& $verb)) "and asked twice it stays so"
Check ((Until 8 { @(Get-Process Kept -ErrorAction SilentlyContinue).Count -eq 0 }) -ge 0) "and nothing of Kept is left running ($((Get-CimInstance Win32_Process -Filter "Name='Kept.exe'" | ForEach-Object { $_.CommandLine }) -join ' | '))"
Check ((Default on) -and (& $verb) -eq "kept") "--default on without a running Kept"
Start-Sleep 3; Check ((& $helper) -eq 1) "and the helper for Windows + E runs ($(& $helper))"
Start-Process "$work\Two"; In-Kept "Two" "a folder after --default on, with Kept not running,"
# A first installing with the box unticked: the new copy leaves File Explorer alone at its first start.
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1
Set-Content "$env:LOCALAPPDATA\Kept\settings.txt" "clipboard=0"; Default off | Out-Null
$quiet = $env:KEPT_QUIET; Remove-Item Env:KEPT_QUIET -ErrorAction SilentlyContinue
$p = Start-Process $Exe "`"$work`"" -PassThru; Start-Sleep 5; $env:KEPT_QUIET = $quiet
$w = [S]::Of("KeptWindow")[0].Key; [S]::MoveWindow($w, 10, 10, 1000, 690, $true) | Out-Null; [S]::SetForegroundWindow($w) | Out-Null; Start-Sleep 1; Shot "first-start-unticked"
Check ($null -eq (& $verb)) "a new copy whose installer box was unticked leaves File Explorer in place"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
"$fails failed"
if ($fails) { exit 1 }
