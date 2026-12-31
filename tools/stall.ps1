# Watches the windows of Kept while another check runs. When one does not answer for more than a second, it writes down
# what every thread of Kept is doing at that moment. Lines: STALL. Ends with the process whose number it is given.
param([int]$With, [string]$Out)
Add-Type @"
using System; using System.Collections.Generic; using System.Diagnostics; using System.IO; using System.Runtime.InteropServices; using System.Text;
public static class S {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int id);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint how, uint ms, out IntPtr r);
  [DllImport("kernel32.dll")] static extern IntPtr OpenThread(uint a, bool i, int id);
  [DllImport("kernel32.dll")] static extern int SuspendThread(IntPtr t);
  [DllImport("kernel32.dll")] static extern int ResumeThread(IntPtr t);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr t);
  [DllImport("kernel32.dll")] static extern bool GetThreadContext(IntPtr t, IntPtr c);
  [DllImport("dbghelp.dll")] static extern bool SymInitialize(IntPtr p, string path, bool all);
  [DllImport("dbghelp.dll")] static extern bool SymCleanup(IntPtr p);
  [DllImport("dbghelp.dll")] static extern bool SymFromAddr(IntPtr p, ulong a, out ulong off, IntPtr s);
  [DllImport("dbghelp.dll")] static extern IntPtr SymFunctionTableAccess64(IntPtr p, ulong a);
  [DllImport("dbghelp.dll")] static extern ulong SymGetModuleBase64(IntPtr p, ulong a);
  [DllImport("dbghelp.dll")] static extern bool StackWalk64(uint machine, IntPtr p, IntPtr t, IntPtr frame, IntPtr c, IntPtr read, Fn table, Mod modu, IntPtr tr);
  delegate IntPtr Fn(IntPtr p, ulong a); delegate ulong Mod(IntPtr p, ulong a);
  static Fn table = SymFunctionTableAccess64; static Mod modu = SymGetModuleBase64;
  public static List<IntPtr> Windows() { var all = new List<IntPtr>(); EnumWindows((h, l) => { var s = new StringBuilder(64); GetClassName(h, s, 64); if (s.ToString() == "KeptWindow" && IsWindowVisible(h)) all.Add(h); return true; }, IntPtr.Zero); return all; }
  public static bool Answers(IntPtr h, uint ms) { IntPtr r; return SendMessageTimeout(h, 0, IntPtr.Zero, IntPtr.Zero, 0, ms, out r) != IntPtr.Zero; }
  public static string Threads(IntPtr h) {
    int id; int main = GetWindowThreadProcessId(h, out id); var o = new StringBuilder(); var p = Process.GetProcessById(id); IntPtr at = p.Handle;
    // The thread of the window is held at once: a moment later it may go on.
    IntPtr first = OpenThread(0x4A, false, main); SuspendThread(first);
    SymInitialize(at, null, true);
    var mods = new List<ProcessModule>(); for (int i = 0; i < 20; i++) try { foreach (ProcessModule m in Process.GetProcessById(id).Modules) mods.Add(m); break; } catch (Exception) { mods.Clear(); }
    foreach (ProcessThread t in p.Threads) {
      IntPtr th = OpenThread(0x4A, false, t.Id); if (th == IntPtr.Zero) continue;
      IntPtr raw = Marshal.AllocHGlobal(1300 + 16), c = (IntPtr)(((long)raw + 15) & ~15L), f = Marshal.AllocHGlobal(300), sy = Marshal.AllocHGlobal(400);
      for (int i = 0; i < 1232; i += 8) Marshal.WriteInt64(c, i, 0); for (int i = 0; i < 296; i += 8) Marshal.WriteInt64(f, i, 0);
      Marshal.WriteInt32(c, 0x30, 0x10000B); SuspendThread(th);
      o.AppendLine((t.Id == main ? "MAIN thread " : "thread ") + t.Id);
      if (GetThreadContext(th, c)) {
        // Address: offset, segment, mode. The program counter, then the return, the frame and the stack.
        Marshal.WriteInt64(f, 0, Marshal.ReadInt64(c, 0xF8)); Marshal.WriteInt32(f, 12, 3); Marshal.WriteInt64(f, 32, Marshal.ReadInt64(c, 0xA0)); Marshal.WriteInt32(f, 44, 3); Marshal.WriteInt64(f, 48, Marshal.ReadInt64(c, 0x98)); Marshal.WriteInt32(f, 60, 3);
        for (int n = 0; n < 45 && StackWalk64(0x8664, at, th, f, c, IntPtr.Zero, table, modu, IntPtr.Zero); n++) {
          ulong a = (ulong)Marshal.ReadInt64(f, 0); if (a == 0) break; string where = a.ToString("X");
          foreach (var m in mods) { ulong b = (ulong)m.BaseAddress.ToInt64(); if (a >= b && a < b + (ulong)m.ModuleMemorySize) { where = m.ModuleName + "+" + (a - b).ToString("X"); break; } }
          for (int i = 0; i < 400; i += 8) Marshal.WriteInt64(sy, i, 0); Marshal.WriteInt32(sy, 0, 88); Marshal.WriteInt32(sy, 80, 300); ulong off;
          if (SymFromAddr(at, a, out off, sy)) where += " " + Marshal.PtrToStringAnsi((IntPtr)((long)sy + 84)) + "+" + off.ToString("X");
          o.AppendLine("   " + where);
        }
      }
      ResumeThread(th); CloseHandle(th); Marshal.FreeHGlobal(raw); Marshal.FreeHGlobal(f); Marshal.FreeHGlobal(sy);
    }
    ResumeThread(first); CloseHandle(first); SymCleanup(at); return o.ToString();
  }
}
"@
Add-Content $Out "STALL watching, $([IntPtr]::Size * 8) bits"
while (Get-Process -Id $With -ErrorAction SilentlyContinue) {
  foreach ($h in [S]::Windows()) {
    if ([S]::Answers($h, 700)) { continue }
    $since = Get-Date; $n = 0
    do {
      if ($n -lt 3) { try { $all = [S]::Threads($h) + "$((Get-Counter "\PhysicalDisk(_Total)\Avg. Disk Queue Length" -ErrorAction SilentlyContinue).CounterSamples.CookedValue) waiting for the disk" } catch { $all = "could not look: $_" }; Add-Content $Out (("STALL $(Get-Date -Format HH:mm:ss.fff) window $h does not answer`n$all") -replace "(?m)^", "STALL ") }
      $n++; $done = [S]::Answers($h, 2500)
    } while (-not $done -and [S]::Windows().Contains($h))
    Add-Content $Out "STALL over after $(((Get-Date) - $since).TotalSeconds + 0.7) seconds"
  }
  Start-Sleep -Milliseconds 300
}
