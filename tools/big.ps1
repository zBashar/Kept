# One large film from one drive to another, with Kept's window open on the folder it arrives in: how long does the end
# take, and who holds the file meanwhile? The same with Windows' own window, to compare.
param([string]$Exe = ".\Kept.exe", [string]$New = "", [int]$GB = 6)
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  delegate bool E(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(E e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint ms, out IntPtr r);
  public static string Work() { var o = ""; EnumWindows((h, l) => { var c = new StringBuilder(99); GetClassName(h, c, 99); var t = new StringBuilder(200); GetWindowText(h, t, 200);
    if (IsWindowVisible(h) && (c.ToString() == "OperationStatusWindow" || c.ToString() == "KeptWork")) o += c + "=" + t + "; "; return true; }, IntPtr.Zero); return o; }
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct I { public int id; public int a, b; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=256)] public string n; [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] public string s; public int c, d, e, f; }
  [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode)] static extern int RmStartSession(out uint h, int f, StringBuilder k);
  [DllImport("rstrtmgr.dll")] static extern int RmEndSession(uint h);
  [DllImport("rstrtmgr.dll", CharSet=CharSet.Unicode)] static extern int RmRegisterResources(uint h, uint n, string[] f, uint a, IntPtr b, uint c, IntPtr d);
  [DllImport("rstrtmgr.dll")] static extern int RmGetList(uint h, out uint need, ref uint got, [In, Out] I[] l, ref uint why);
  public static string Holds(string file) { uint h; if (RmStartSession(out h, 0, new StringBuilder(64)) != 0) return "?"; RmRegisterResources(h, 1, new[] { file }, 0, IntPtr.Zero, 0, IntPtr.Zero);
    uint need, got = 20, why = 0; var l = new I[20]; RmGetList(h, out need, ref got, l, ref why); RmEndSession(h); var o = ""; for (int i = 0; i < got && i < 20; i++) o += l[i].n + "(" + l[i].id + ") "; return o; }
}
"@
function Shot($name) { $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $b = New-Object Drawing.Bitmap $s.Width, $s.Height; [Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size); $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png); "SHOT $name " + [Convert]::ToBase64String($m.ToArray()) }
Get-PSDrive -PSProvider FileSystem | ForEach-Object { "drive $($_.Name): $([math]::Round($_.Free / 1GB)) GB free" }
$from = "D:\Card"; $to = [Environment]::GetFolderPath("Desktop"); New-Item -ItemType Directory -Force $from, $to | Out-Null
Invoke-WebRequest "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip" -OutFile ff.zip; Expand-Archive ff.zip ff -Force
$ff = (Get-ChildItem ff -Recurse -Filter ffmpeg.exe | Select-Object -First 1).FullName
& $ff -v error -y -f lavfi -i "testsrc2=size=1920x1080:rate=30:duration=20" -c:v libx264 -pix_fmt yuv420p small.mov
# The same film as large as one from a camera: room that nobody plays before the list of its pictures, which stays at the end.
$b = [IO.File]::ReadAllBytes("$PWD\small.mov"); $at = 0; $moov = -1
while ($at + 8 -le $b.Length) { $n = [int64]$b[$at] * 16777216 + $b[$at + 1] * 65536 + $b[$at + 2] * 256 + $b[$at + 3]; $k = [Text.Encoding]::ASCII.GetString($b, $at + 4, 4); "part $k $n"; if ($k -eq "moov") { $moov = $at }; if ($n -lt 8) { break }; $at += $n }
$film = "$from\day4.mov"; $w = [IO.File]::Create($film); $w.Write($b, 0, $moov); $n = [int64]$GB * 1GB; $head = [byte[]](0, 0, 0, 1, 0x66, 0x72, 0x65, 0x65) + [BitConverter]::GetBytes($n)[7..0]; $w.Write($head, 0, 16)
$junk = New-Object byte[] (64MB); (New-Object Random 4).NextBytes($junk); $left = $n - 16; while ($left -gt 0) { $c = [math]::Min($left, $junk.Length); $w.Write($junk, 0, $c); $left -= $c }
$w.Write($b, $moov, $b.Length - $moov); $w.Close(); $size = (Get-Item $film).Length; "the film: $size bytes"
$data = "$env:LOCALAPPDATA\Kept"; New-Item -ItemType Directory -Force $data | Out-Null
$there = "$to\day4.mov"

$stack = $false; $cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"; "debugger: $(Test-Path $cdb)"
# What Kept waits for while the film is there and the window still stands.
function Stack($id) { $c = (Get-Counter "\Cache\Dirty Pages", "\PhysicalDisk(*)\Disk Write Bytes/sec").CounterSamples | ForEach-Object { "$($_.Path.Split('\')[-2..-1] -join ' ') $([math]::Round($_.CookedValue / 1MB, 3))M" }; "  drives: $($c -join '; ')"
  if (Test-Path $cdb) { & $cdb -pv -p $id -y "srv*C:\sym*https://msdl.microsoft.com/download/symbols" -c "~*kc 40;q" 2>&1 | ForEach-Object { "  stack $_" } } }
function Copy-Film($name, $where, $lines, $cancel = 0) {
  Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 1; Remove-Item $there -ErrorAction SilentlyContinue
  [IO.File]::WriteAllLines("$data\settings.txt", [string[]](@("seen=1", "offered=1", "chosen=1", "extensions=1") + $lines))
  $p = Start-Process $Exe "`"$where`"" -PassThru; foreach ($i in 1..60) { $p.Refresh(); if ($p.MainWindowHandle -ne 0) { break }; Start-Sleep -Milliseconds 250 }
  Start-Sleep 3; $h = $p.MainWindowHandle; [M]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 1000, 700, 0x14) | Out-Null; [M]::SetForegroundWindow($h) | Out-Null
  $l = New-Object Collections.Specialized.StringCollection; [void]$l.Add($film); [Windows.Forms.Clipboard]::SetFileDropList($l); Start-Sleep -Milliseconds 500
  [Windows.Forms.SendKeys]::SendWait("^v"); $t = [Diagnostics.Stopwatch]::StartNew(); $said = ""; $full = 0; $seen = $false; $slow = 0; $shot = 0
  while ($t.Elapsed.TotalSeconds -lt 600) {
    Start-Sleep -Milliseconds 200; $r = [IntPtr]::Zero; $q = [Diagnostics.Stopwatch]::StartNew(); [void][M]::SendMessageTimeout($h, 0, [IntPtr]::Zero, [IntPtr]::Zero, 2, 5000, [ref]$r); $slow = [math]::Max($slow, $q.ElapsedMilliseconds)
    $work = [M]::Work(); if ($work) { $seen = $true }
    if ($work -match "(99|100)%" -and -not $full) { $full = $t.Elapsed.TotalSeconds }
    if ($work -ne $said -and ($work -match "[05]%|9[5-9]%|100%" -or -not $work)) { "{0,7:n1} s  {1}  held by: {2}" -f $t.Elapsed.TotalSeconds, $work, [M]::Holds($there); $said = $work }
    if (($full -or $work -match "9[6-9]%") -and -not $script:stack -and $work -like "Operation*" -and -not [M]::Holds($there)) { $script:stack = $true; Stack $p.Id }
    if ($full -and $t.Elapsed.TotalSeconds - $full -gt 5 * ($shot + 1) -and $shot -lt 3) { $shot++; "at the end for $(5 * $shot) s, held by: $([M]::Holds($there))"; Shot "$name-end-$shot" }
    if ($cancel -and $work -match "$cancel%") { break }
    if ($seen -and -not $work) { break }
    if (-not $seen -and $t.Elapsed.TotalSeconds -gt 20) { "no window came"; Shot "$name-nothing"; break }
  }
  "RESULT $name : $([math]::Round($t.Elapsed.TotalSeconds, 1)) s in all, $([math]::Round($(if ($full) { $t.Elapsed.TotalSeconds - $full } else { 0 }), 1)) s at 99 % and more, Kept's window slow to answer for at most $slow ms, whole: $((Get-Item $there -ErrorAction SilentlyContinue).Length -eq $size)"
  Shot "$name-after"; Start-Sleep 2
  $p.Refresh(); "  processor time of Kept: $([math]::Round($p.TotalProcessorTime.TotalSeconds, 1)) s, read: $([math]::Round((Get-CimInstance Win32_Process -Filter "ProcessId=$($p.Id)").ReadTransferCount / 1GB, 1)) GB, held by: $([M]::Holds($there))"
}
Copy-Film "before" $to @("view=0`t0`t0`t0")
$stack = $false; Copy-Film "before-again" $to @("view=160`t0`t0`t0")
if (Test-Path $New) { $Exe = (Resolve-Path $New).Path; Copy-Film "after" $to @("view=0`t0`t0`t0"); Copy-Film "after-again" $to @("view=160`t0`t0`t0"); "the same film: $((Get-FileHash $film).Hash -eq (Get-FileHash $there).Hash)" }
Get-Process Kept | Stop-Process -Force; Remove-Item $there
$job = Start-Job { param($f, $d) (New-Object -ComObject Shell.Application).NameSpace($d).CopyHere($f, 16) } -ArgumentList $film, $to; $t = [Diagnostics.Stopwatch]::StartNew(); $said = ""
while ($job.State -eq "Running" -and $t.Elapsed.TotalSeconds -lt 300) { $w = [M]::Work(); if ($w -ne $said) { $said = $w; "{0,7:n1} s  {1}  held by: {2}" -f $t.Elapsed.TotalSeconds, $w, [M]::Holds($there) }; Start-Sleep -Milliseconds 200 }
"RESULT windows alone: $([math]::Round($t.Elapsed.TotalSeconds, 1)) s"
