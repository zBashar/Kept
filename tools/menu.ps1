# Reads Kept's open right-click menu the way a screen reader does, and holds it against what Windows itself offers for
# the same file: no line of Windows or of another program may be missing.
param([string]$File)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$fails = 0
Add-Type @"
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public class M {
  public delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  public static List<IntPtr> Open() { var all = new List<IntPtr>(); EnumWindows((h, l) => { var c = new StringBuilder(64); GetClassName(h, c, 64); if (IsWindowVisible(h) && c.ToString() == "KeptMenu") all.Add(h); return true; }, IntPtr.Zero); return all; }
}
"@
$isLine = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::MenuItem)
$names = @(); $clock = [Diagnostics.Stopwatch]::StartNew()
foreach ($try in 1..4) {
  $open = [M]::Open(); "menus on the screen: $($open.Count) ($($clock.ElapsedMilliseconds) ms)"
  foreach ($h in $open) { $names = @([Windows.Automation.AutomationElement]::FromHandle($h).FindAll([Windows.Automation.TreeScope]::Children, $isLine) | ForEach-Object { $_.Current.Name }); if ($names.Count) { break } }
  if ($names.Count) { break }; Start-Sleep -Milliseconds 500
}
"the menu says: " + ($names -join " | ")
if ($names.Count -gt 5) { "ok      a screen reader can read the lines of the menu ($($names.Count))" } else { "FAILED  a screen reader can read the lines of the menu ($($names.Count))" }
$plain = { param($t) ($t -replace "&", "").Trim() }
$there = @((New-Object -ComObject Shell.Application).NameSpace((Split-Path $File)).ParseName((Split-Path $File -Leaf)).Verbs() | ForEach-Object { & $plain $_.Name } | Where-Object { $_ })
"Windows says: " + ($there -join " | ")
$gone = @($there | Where-Object { $names -cnotcontains $_ })
if ($there.Count -gt 3 -and -not $gone.Count) { "ok      every line Windows offers is in Kept's menu ($($there.Count))" } else { "FAILED  every line Windows offers is in Kept's menu; missing: $($gone -join ', ')" }
