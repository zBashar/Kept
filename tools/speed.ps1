# Times Kept against File Explorer and, when given, an older Kept. A window counts as ready when its picture stops changing.
param([string]$Exe = ".\Kept.exe", [string]$Old = "", [int]$Files = 100000)
$ErrorActionPreference = "Continue"
Add-Type -ReferencedAssemblies System.Drawing, System.Drawing.Common, System.Drawing.Primitives, System.Collections -TypeDefinition @"
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class T {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr h);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr h, int w, int t);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr h, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int t, IntPtr s, int sx, int sy, uint op);
  [DllImport("gdi32.dll")] static extern int GetBitmapBits(IntPtr b, int n, byte[] to);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  static IntPtr screen = GetDC(IntPtr.Zero), memory = CreateCompatibleDC(screen), bitmap = CreateCompatibleBitmap(screen, 1000, 740);
  static byte[] bits = new byte[1000 * 740 * 4];
  static ulong Look() { SelectObject(memory, bitmap); BitBlt(memory, 0, 0, 1000, 740, screen, 0, 0, 0xCC0020); GetBitmapBits(bitmap, bits.Length, bits);
    ulong v = 14695981039346656037; for (int i = 0; i < bits.Length; i += 8) v = (v ^ BitConverter.ToUInt64(bits, i)) * 1099511628211; return v; }
  static IntPtr Find(string wanted) { IntPtr f = IntPtr.Zero; EnumWindows((h, l) => { var c = new StringBuilder(64); GetClassName(h, c, 64); if (IsWindowVisible(h) && c.ToString() == wanted) { f = h; return false; } return true; }, IntPtr.Zero); return f; }
  public static void Close(string c) { for (int i = 0; i < 100; i++) { var h = Find(c); if (h == IntPtr.Zero) return; if (i % 20 == 0) PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(50); } }
  // Milliseconds until a window of the kind is there, and until the screen has not changed any more for 1.2 seconds.
  public static double[] Open(string exe, string arguments, string kind) {
    ulong last = Look(); double window = -1, change = -1; var w = Stopwatch.StartNew();
    Process.Start(new ProcessStartInfo(exe, arguments) { UseShellExecute = false });
    while (w.Elapsed.TotalSeconds < 25) {
      double now = w.Elapsed.TotalMilliseconds;
      if (window < 0 && Find(kind) != IntPtr.Zero) window = now;
      ulong v = Look(); if (v != last) { last = v; change = now; }
      if (window >= 0 && change >= 0 && now - change > 1200) break;
      Thread.Sleep(3);
    }
    return new double[] { window, change };
  }
}
"@
[T]::SetCursorPos(1010, 300) | Out-Null
$big = "C:\Speed\Big"; $small = "C:\Speed\Small"
New-Item -ItemType Directory -Force $big, $small | Out-Null
$ends = ".txt", ".png", ".psd", ".ai", ".pdf", ".docx"
foreach ($i in 1..$Files) { [IO.File]::Create("$big\File $i$($ends[$i % 6])").Close() }
foreach ($i in 1..40) { Set-Content "$small\File $i.txt" "x" }
"made $Files files"
$apps = @(@("File Explorer", "explorer.exe", "CabinetWClass"), @("Kept", (Resolve-Path $Exe).Path, "KeptWindow"))
if ($Old) { $apps += ,@("Kept before", (Resolve-Path $Old).Path, "KeptWindow") }
foreach ($where in $small, $big) { foreach ($a in $apps) {
  $runs = foreach ($n in 1..5) {
    if ($a[0] -ne "File Explorer") { Get-Process Kept*, Old* -ErrorAction SilentlyContinue | Stop-Process -Force; Remove-Item "$env:LOCALAPPDATA\Kept\settings.txt" -ErrorAction SilentlyContinue }
    $r = [T]::Open($a[1], "`"$where`"", $a[2]); [T]::Close($a[2]); Start-Sleep -Milliseconds 700; ,$r
  }
  "SPEED $($a[0]), $(Split-Path $where -Leaf): window " + (($runs | ForEach-Object { [int]$_[0] }) -join " ") + ", finished " + (($runs | ForEach-Object { [int]$_[1] }) -join " ") + " ms"
} }
# With Kept waiting in the background, as it does in place of File Explorer.
$p = Start-Process $apps[1][1] "--wait" -PassThru; Start-Sleep 8
foreach ($where in $small, $big) {
  $runs = foreach ($n in 1..5) { $r = [T]::Open($apps[1][1], "`"$where`"", "KeptWindow"); if ($n -eq 1) { $second = [IntPtr]0 }; ,$r; Start-Sleep -Milliseconds 300; Get-Process Kept | Stop-Process -Force; Start-Process $apps[1][1] "--wait"; Start-Sleep 3 }
  "SPEED Kept, waiting, $(Split-Path $where -Leaf): window " + (($runs | ForEach-Object { [int]$_[0] }) -join " ") + ", finished " + (($runs | ForEach-Object { [int]$_[1] }) -join " ") + " ms"
}
Get-Process Kept -ErrorAction SilentlyContinue | Stop-Process -Force
Join-Path (Split-Path $Exe) tests.exe | ForEach-Object { & $_ speed $big } | ForEach-Object { "SPEED $_" }
exit 0
