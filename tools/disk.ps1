# A drive that comes and goes while Kept runs: searched when it is plugged in, let go when it is ejected, and pulled out in
# the middle of a copy. The drive is a file that Windows takes for a disk.
param([string]$Exe = ".\Kept.exe", [switch]$Report)
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes, WindowsBase
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint param, IntPtr value, uint flags);
  [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode)] static extern int CM_Locate_DevNodeW(out uint node, string id, uint flags);
  [DllImport("cfgmgr32.dll", CharSet = CharSet.Unicode)] static extern int CM_Query_And_Remove_SubTreeW(uint node, out int type, StringBuilder name, int length, uint flags);
  // As "Safely remove hardware" does it. Empty when the drive was let go.
  public static string Eject(string id) {
    uint node; int e = CM_Locate_DevNodeW(out node, id, 0); if (e != 0) return "not found " + e;
    int type; var name = new StringBuilder(260); e = CM_Query_And_Remove_SubTreeW(node, out type, name, 260, 1); return e == 0 ? "" : "error " + e + ", held by kind " + type + " " + name;
  }
}
"@
[M]::SetProcessDPIAware() | Out-Null; [M]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
$env:KEPT_QUIET = "1"; $fails = 0; $n = 0; $vhd = "C:\stick.vhd"
function Check($ok, $what) { if ($ok) { "ok      $what" } elseif ($Report) { "SEEN    not so: $what" } else { "FAILED  $what"; $script:fails++ } }
function Keys($k, $wait = 500) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Shot($name) {
  $script:n++; $b = New-Object Drawing.Bitmap 1024, 740; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $('{0:d2}' -f $script:n)-$name " + [Convert]::ToBase64String($m.ToArray())
}
function Until($what, $for = 10) { $t = [Diagnostics.Stopwatch]::StartNew(); while ($t.Elapsed.TotalSeconds -lt $for) { if (& $what) { return $true }; Start-Sleep -Milliseconds 300 }; $false }
function Part($lines) { Set-Content C:\part.txt $lines; diskpart /s C:\part.txt | Out-Null }
function Plug {
  Part "select vdisk file=$vhd", "attach vdisk"; pnputil /scan-devices | Out-Null
  if (-not (Until { Test-Path V:\ } 4)) {
    # Windows Server gives a new drive no letter by itself.
    $d = Get-Disk | Where-Object { $_.FriendlyName -like "*Virtual Disk*" -and $_.Size -lt 2GB }; "disk: $($d.Number) $($d.OperationalStatus) offline $($d.IsOffline)"; $d | Set-Disk -IsOffline $false; $d | Set-Disk -IsReadOnly $false
    $d | Get-Partition | Where-Object { $_.Size -gt 100MB } | Set-Partition -NewDriveLetter V
  }
  if (-not (Until { Test-Path V:\ } 15)) { "the drive did not come" } }
function Pull { Part "select vdisk file=$vhd", "detach vdisk" }
function Eject {
  $id = (Get-CimInstance Win32_DiskDrive | Where-Object { $_.Model -like "*Virtual Disk*" -and $_.Size -lt 2GB } | Select-Object -First 1).PNPDeviceID
  foreach ($i in 1..4) { $why = [M]::Eject($id); if (-not $why) { return "" }; Start-Sleep 1 }; $why
}
function Alive($what) { $script:p.Refresh(); $gone = $script:p.HasExited; $hung = [M]::IsHungAppWindow($script:h); Check (-not $gone -and -not $hung) "alive: $what (gone $gone $(if ($gone) { $script:p.ExitCode }), hung $hung, window $($script:h))" }
function Open($where) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1; $data = "$env:LOCALAPPDATA\Kept"; New-Item -ItemType Directory -Force $data | Out-Null
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]]@("seen=1", "offered=1", "chosen=1", "extensions=1", "kit_style=Windows"))
  $script:p = Start-Process $Exe "`"$where`"" -PassThru; [void](Until { $script:p.Refresh(); $script:p.MainWindowHandle -ne 0 } 15); Start-Sleep 2; $script:h = $script:p.MainWindowHandle
  [M]::SetWindowPos($script:h, [IntPtr]::Zero, 0, 0, 1010, 700, 0x14) | Out-Null; [M]::SetForegroundWindow($script:h) | Out-Null; Start-Sleep 1
}
function Listed($name) {
  $c = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::NameProperty), $name
  $null -ne [Windows.Automation.AutomationElement]::FromHandle($script:h).FindFirst([Windows.Automation.TreeScope]::Descendants, $c)
}
# What the list of all names knows: the search over the whole PC answers from it alone.
function Found($name) { [M]::SetForegroundWindow($script:h) | Out-Null; Keys "{ESC}" 200; Keys "{ESC}" 200; Keys "^f" 300; Keys "^a" 100; Keys $name 1500; Listed "$name.txt" }

New-Item -ItemType Directory -Force C:\Studio | Out-Null; Set-Content C:\Studio\Brief.txt "x"
Part "create vdisk file=$vhd maximum=900 type=expandable", "select vdisk file=$vhd", "attach vdisk", "create partition primary", "format fs=ntfs quick label=Stick", "assign letter=V"
[void](Until { Test-Path V:\ } 20); New-Item -ItemType Directory -Force V:\Shoots | Out-Null; Set-Content V:\Shoots\zebrafilm.txt "x"
$free = Eject; if ($free) { "this PC does not let the drive go even without Kept: $free" }; Pull; Start-Sleep 1; Plug

Open C:\Studio; Start-Sleep 6; $why = Eject; Check (-not $why) "a drive that is not open in Kept is ejected $why"; Pull; Start-Sleep 7; Plug
Open "V:\Shoots"; Shot "open"; $why = Eject; Check (-not $why) "a drive that is open in Kept is ejected $why"; Start-Sleep 3; Alive "after that"; Shot "ejected"; Check (-not (Listed "zebrafilm.txt")) "its files are no longer shown as if they were there"
Pull; Start-Sleep 2; Plug; Check (Until { Listed "zebrafilm.txt" } 15) "and they show again when it is back"; Set-Content V:\Shoots\otter.txt "x"; Check (Until { Listed "otter.txt" } 6) "and what is new in it shows by itself"; Shot "back"; Pull; Start-Sleep 7

Remove-Item "$env:LOCALAPPDATA\Kept\names.bin" -ErrorAction SilentlyContinue; Open "::pc"; $read = [Diagnostics.Stopwatch]::StartNew(); [void](Until { Test-Path "$env:LOCALAPPDATA\Kept\names.bin" } 420); "all disks are read after $([int]$read.Elapsed.TotalSeconds) s"
Check (Until { [bool](Found "Brief") } 90) "the names of this PC are there"; Check (-not (Found "zebrafilm")) "a drive that is not there has nothing to find"
Plug; $there = Until { [bool](Found "zebrafilm") } 60; Check $there "a drive that was plugged in later is searched"; Shot "found"
Set-Content V:\Shoots\heronfilm.txt "x"; Check (Until { [bool](Found "heronfilm") } 20) "and what is new on it"
Pull; Start-Sleep 7; Check (-not (Found "zebrafilm")) "pulled out, its files are gone from the search"; Alive "after the drive was pulled out"; Shot "gone"
Plug; Check (Until { [bool](Found "zebrafilm") } 60) "and back when it is back"

# Pulled out in the middle of a copy: no half file taken for a whole one, a plain word about it, and Kept goes on.
$film = New-Object byte[] (64MB); (New-Object Random 1).NextBytes($film); $f = [IO.File]::Create("C:\Studio\Film.mov"); foreach ($i in 1..11) { $f.Write($film, 0, $film.Length) }; $f.Close()
Open "V:\Shoots"; $l = New-Object Collections.Specialized.StringCollection; [void]$l.Add("C:\Studio\Film.mov"); [Windows.Forms.Clipboard]::SetFileDropList($l); [M]::SetForegroundWindow($h) | Out-Null; Keys "^v" 100
[void](Until { (Get-ChildItem V:\Shoots -Filter "Film*" -ErrorAction SilentlyContinue).Count -gt 0 } 5); Dismount-DiskImage -ImagePath $vhd | Out-Null; Start-Sleep 3; Shot "pulled"; Alive "a drive pulled out in the middle of a copy"
Keys "{ESC}" 800; Keys "{ESC}" 800; Shot "pulled-after"; Alive "and after the message"; Check ((Get-Item C:\Studio\Film.mov).Length -eq 11 * 64MB) "the film itself is untouched"
Plug; Start-Sleep 1; $there = Test-Path V:\Shoots\Film.mov; "the film is there: $there"; Check (-not $there -or (Get-FileHash V:\Shoots\Film.mov).Hash -eq (Get-FileHash C:\Studio\Film.mov).Hash) "no half film under the name of the whole one"
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Pull
if ($fails) { "$fails failed"; exit 1 }; "all right"
