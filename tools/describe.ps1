# Asks a Kept window what it is made of, the way a screen reader does, or Snipt when it captures one panel.
# Run on its own by try.ps1, so that the asking is over before the mouse and the keys are used again.
param([long]$Window, [int]$Stay = 0)
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
try {
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, WindowsBase
  $A = [Windows.Automation.AutomationElement]; $all = [Windows.Automation.Condition]::TrueCondition; $below = [Windows.Automation.TreeScope]::Children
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
