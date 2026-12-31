# Asks a Kept window what it is made of, the way a screen reader does, or Snipt when it captures one panel.
# Run on its own by try.ps1, so that the asking is over before the mouse and the keys are used again.
# -Sheet: the settings are open, and are read and used the way a screen reader does it.
param([long]$Window, [int]$Stay = 0, [switch]$Sheet)
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
try {
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
  $A = [Windows.Automation.AutomationElement]; $all = [Windows.Automation.Condition]::TrueCondition; $below = [Windows.Automation.TreeScope]::Children
  if ($Sheet) {
    function Parts { $s = $A::FromHandle([IntPtr]$Window).FindAll($below, $all) | Where-Object { $_.Current.Name -eq "Settings" } | Select-Object -First 1; if ($s) { @($s.FindAll($below, $all)) } }
    function Part($name) { Parts | Where-Object { $_.Current.Name -eq $name -and $_.Current.ControlType.ProgrammaticName -ne "ControlType.Text" } | Select-Object -First 1 }
    function Turn($name) { (Part $name).GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select(); Start-Sleep 1 }
    $names = @(Parts | ForEach-Object { $_.Current.Name }); "parts   $($names -join ' | ')"
    Check (@("Style", "Files", "Windows", "Tools", "About", "Frosted", "Make it universal", "Check for updates", "Close the settings" | Where-Object { $names -notcontains $_ }).Count -eq 0) "the open settings say what is in them: $($names.Count)"
    $r = (Part "Files").Current.BoundingRectangle; $under = $A::FromPoint((New-Object Windows.Point ($r.X + $r.Width / 2), ($r.Y + $r.Height / 2))).Current
    Check ($under.Name -eq "Files" -and $under.ControlType.ProgrammaticName -eq "ControlType.TabItem") "what is under a point of the settings is found: $($under.ControlType.ProgrammaticName) '$($under.Name)'"
    $twice = @(Parts | Where-Object { $_.Current.ControlType.ProgrammaticName -eq "ControlType.RadioButton" } | ForEach-Object { $_.Current.Name } | Group-Object | Where-Object { $_.Count -gt 1 }); Check ($twice.Count -eq 0) "no two choices have the same name: $($twice.Name -join ', ')"
    Turn "Files"; $p = [Windows.Automation.TogglePattern]::Pattern; $states = foreach ($i in 1..3) { "$((Part 'Show hidden files').GetCurrentPattern($p).Current.ToggleState)"; if ($i -lt 3) { (Part "Show hidden files").GetCurrentPattern($p).Toggle(); Start-Sleep 1 } }
    Check ($states[0] -ne $states[1] -and $states[0] -eq $states[2]) "a switch can be read and turned: $($states -join ', ')"
    Turn "Tools"; $names = @(Parts | ForEach-Object { $_.Current.Name }); Check ($names -contains "DUNE") "a tool that came while the window was open is there: $($names -join ' | ')"
    Turn "Style"
    exit $fails
  }
  $said = @{}
  foreach ($k in $A::FromHandle([IntPtr]$Window).FindAll($below, $all)) {
    $c = $k.Current; $r = $c.BoundingRectangle; $said[$c.Name] = $k
    "part    $($c.ControlType.ProgrammaticName) '$($c.Name)' at $([int]$r.X),$([int]$r.Y) size $([int]$r.Width)x$([int]$r.Height)"
  }
  Check (@("Tabs", "Navigation", "Tools", "Places", "Files", "Status" | Where-Object { -not $said.ContainsKey($_) }).Count -eq 0) "the window says what it is made of"
  $r = $said["Files"].Current.BoundingRectangle; $side = $said["Places"].Current.BoundingRectangle
  Check ($r.Width -gt 300 -and $r.Height -gt 300 -and $r.X -ge $side.Right - 1 -and $r.Right -le 1012) "the files are where they are said to be: $([int]$r.X),$([int]$r.Y) $([int]$r.Width)x$([int]$r.Height)"
  $rows = @($said["Files"].FindAll($below, $all) | ForEach-Object { $_.Current.Name })
  Check ($rows -contains "Brief.pdf" -and $rows -contains "Clients") "each file that shows is said too: $($rows.Count)"
  $under = $A::FromPoint((New-Object Windows.Point 500, 300)).Current
  Check ($under.ControlType.ProgrammaticName -eq "ControlType.ListItem") "what is under a point of the list is found: $($under.ControlType.ProgrammaticName) '$($under.Name)'"
  $scroll = $null; Check ($said["Files"].TryGetCurrentPattern([Windows.Automation.ScrollPattern]::Pattern, [ref]$scroll)) "the list says whether it scrolls"
} catch { Check $false "the window says what it is made of: $_" }
if ($Stay) { Start-Sleep $Stay }
exit $fails
