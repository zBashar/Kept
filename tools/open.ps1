# Does a window of Kept ever go missing while it opens? A bright window stands behind, a line across the place of the
# window is read again and again, and the frames are counted in which the bright one shows through after Kept was there.
# Alone, and with another program that gives the window size after size from its first moment on, as an arranger of windows does.
param([string]$Exe = ".\Kept.exe", [int]$Rounds = 6, [switch]$Report, [switch]$Plain)
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text; using System.Threading; using System.Diagnostics;
public static class O {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr after, string c, string t);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr h, int[] about, uint use, out IntPtr bits, IntPtr s, uint o);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr h, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr to, int x, int y, int w, int h, IntPtr from, int fx, int fy, uint how);
  [DllImport("dwmapi.dll")] static extern int DwmFlush();
  public static string Kind = "KeptWindow";
  public static IntPtr Kept() { IntPtr h = IntPtr.Zero; while ((h = FindWindowEx(IntPtr.Zero, h, Kind, null)) != IntPtr.Zero) if (IsWindowVisible(h)) return h; return IntPtr.Zero; }
  public static void Close() { var h = Kept(); if (h != IntPtr.Zero) PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); }
  public static void Place(int x, int y, int w, int t) { SetWindowPos(Kept(), IntPtr.Zero, x, y, w, t, 0x14); }
  // Every frame for a while: how much of the line is the bright colour behind, 0 to 100, and when.
  public static List<double[]> Watch(int ms, bool push) {
    IntPtr screen = GetDC(IntPtr.Zero), dc = CreateCompatibleDC(screen), bits;
    const int W = 400; var about = new int[] { 40, W, -1, 1 | 32 << 16, 0, 0, 0, 0, 0, 0 };
    SelectObject(dc, CreateDIBSection(screen, about, 0, out bits, IntPtr.Zero, 0));
    var line = new int[W]; var all = new List<double[]>(); var clock = Stopwatch.StartNew(); bool over = false;
    var pusher = new Thread(() => {
      while (!over && Kept() == IntPtr.Zero) Thread.Sleep(1);
      var h = Kept(); var since = Stopwatch.StartNew();
      while (!over && since.ElapsedMilliseconds < 420) {
        double p = Math.Min(1, since.ElapsedMilliseconds / 400.0); p = 1 - Math.Pow(1 - p, 3);
        SetWindowPos(h, IntPtr.Zero, (int)(150 - 150 * p), (int)(100 - 90 * p), (int)(660 + 340 * p), (int)(440 + 280 * p), 0x4014); // without waiting for it
        Thread.Sleep(8);
      }
    });
    if (push) pusher.Start();
    while (clock.ElapsedMilliseconds < ms) {
      DwmFlush(); BitBlt(dc, 0, 0, W, 1, screen, 280, 420, 0x00CC0020); Marshal.Copy(bits, line, 0, W);
      double sum = 0; foreach (int c in line) { int r = c >> 16 & 255, g = c >> 8 & 255, b = c & 255; sum += Math.Max(0, Math.Min(1, (Math.Min(r, b) - g) / 255.0)); }
      all.Add(new double[] { clock.Elapsed.TotalMilliseconds, 100 * sum / W });
    }
    over = true; if (push) pusher.Join();
    return all;
  }
}
"@
[O]::SetProcessDPIAware() | Out-Null
Add-Type -Name Anim -Namespace K -MemberDefinition '[StructLayout(LayoutKind.Sequential)] public struct A { public uint s; public int m; } [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint p, ref A v, uint f); [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint p, IntPtr v, uint f);'
$a = New-Object K.Anim+A; $a.s = 8; $a.m = 1; [K.Anim]::SystemParametersInfo(0x49, 8, [ref]$a, 3) | Out-Null; [K.Anim]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3) | Out-Null
$code = @'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$w = New-Object Windows.Forms.Form; $w.FormBorderStyle = 'None'; $w.StartPosition = 'Manual'; $w.Bounds = New-Object Drawing.Rectangle 0, 0, 1024, 768; $w.BackColor = [Drawing.Color]::Magenta; $w.ShowInTaskbar = $false
[Windows.Forms.Application]::Run($w)
'@
$ground = Start-Process pwsh -ArgumentList "-NoProfile", "-WindowStyle", "Hidden", "-EncodedCommand", ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($code))) -PassThru; Start-Sleep 6
New-Item -ItemType Directory -Force "C:\Open", "$env:LOCALAPPDATA\Kept" | Out-Null; foreach ($n in 1..12) { "x" | Set-Content "C:\Open\File $n.txt" }
[IO.File]::WriteAllLines("$env:LOCALAPPDATA\Kept\settings.txt", @("seen=1", "kit_style=Windows", "kit_style_dark=1"))
# The size it opens with next time.
Start-Process $Exe "C:\Open"; Start-Sleep 6; [O]::Place(150, 100, 660, 440); Start-Sleep 2; [O]::Close(); Start-Sleep 2
$fails = 0
# For comparison: a plain window of Windows' own kind, with one colour and nothing of Kept in it, opened and pushed the same way.
$what, $with = $Exe, "C:\Open"; if ($Plain) { $what, $with = (Join-Path (Split-Path $Exe) "tests.exe"), "plain"; [O]::Kind = "PlainWindow" }
foreach ($push in $false, $true) {
  $name = if ($push) { "given size after size" } else { "alone" }; $bad = 0; $came = 0; $most = 0; $times = @()
  $many = if ($push) { $Rounds * 3 } else { $Rounds }
  foreach ($round in 1..$many) {
    if ($Plain) { Start-Process $what $with -WindowStyle Hidden } else { Start-Process $what $with }
    $all = [O]::Watch(3500, $push)
    $first = -1; for ($i = 0; $i -lt $all.Count; $i++) { if ($all[$i][1] -lt 60) { $first = $i; break } }
    if ($first -ge 0) {
      $came++; $low = 100; $gone = @()
      for ($i = $first; $i -lt $all.Count; $i++) { if ($all[$i][1] -lt $low) { $low = $all[$i][1] }; if ($all[$i][1] -gt $low + 25) { $gone += [int]($all[$i][0] - $all[$first][0]) } }
      $bad += $gone.Count; $most = [Math]::Max($most, $gone.Count)
      "        $name, round ${round}: $(($all | Select-Object -Skip ([Math]::Max(0, $first - 2)) -First 45 | ForEach-Object { [int]$_[1] }) -join ' ')$(if ($gone.Count) { "   gone at ms $($gone -join ' ')" })"
    }
    [O]::Close(); Start-Sleep -Milliseconds 1500
  }
  # A plain window of one colour, pushed the same way, also misses a single frame now and then on the test machine (1 in 60
  # openings on 2026-12-29, Kept 1 in 40): that is Windows itself. So one in nine is let through, never two in one opening,
  # and none at all where nobody pushes.
  $allowed = if ($push) { [Math]::Ceiling($many / 9) } else { 0 }
  $good = $bad -le $allowed -and $most -le 1 -and $came -eq $many
  "$(if ($good) { 'ok     ' } elseif ($Report) { 'SEEN   ' } else { 'FAILED ' }) $(if ($Plain) { "for comparison, a plain window" } else { "a window" }) that opens $name stays whole ($came of $many seen, $bad frames without it, $allowed allowed)"; if (-not $good) { $fails++ }
}
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force; Stop-Process $ground.Id -Force -ErrorAction SilentlyContinue
if ($fails -and -not $Report) { exit 1 }; exit 0
