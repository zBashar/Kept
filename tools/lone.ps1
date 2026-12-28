# Stands in for a program that opens something on the Windows key alone, as a taskbar or a search does: it watches
# the keys and writes "lone" when the Windows key went down and up with no other key between, "combo" otherwise.
param([string]$Out)
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @"
using System; using System.IO; using System.Runtime.InteropServices; using System.Windows.Forms;
public static class Lone {
  delegate IntPtr Proc(int code, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Proc p, IntPtr mod, uint thread);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int code, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string name);
  static Proc keep; static bool held, other; static string file;
  static IntPtr Watch(int code, IntPtr w, IntPtr l) {
    if (code == 0) {
      int key = Marshal.ReadInt32(l); bool down = (int)w == 0x100 || (int)w == 0x104;
      if (key == 0x5B || key == 0x5C) {
        if (down) { if (!held) { held = true; other = false; } }
        else { held = false; File.AppendAllText(file, (other ? "combo" : "lone") + "\n"); }
      } else if (down && held) other = true;
    }
    return CallNextHookEx(IntPtr.Zero, code, w, l);
  }
  public static void Run(string path) { file = path; keep = Watch; SetWindowsHookEx(13, keep, GetModuleHandle(null), 0); File.AppendAllText(file, "watching\n"); Application.Run(); }
}
"@
[Lone]::Run($Out)
