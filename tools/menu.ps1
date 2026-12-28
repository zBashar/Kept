# Reads Kept's open right-click menu the way a screen reader does, and holds it against what Windows itself offers for
# the same file: no line of Windows or of another program may be missing.
param([string]$File)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$fails = 0
$root = [Windows.Automation.AutomationElement]::RootElement
$isMenu = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ClassNameProperty), "KeptMenu"
$isLine = New-Object Windows.Automation.PropertyCondition ([Windows.Automation.AutomationElement]::ControlTypeProperty), ([Windows.Automation.ControlType]::MenuItem)
$names = @()
foreach ($try in 1..4) {
  foreach ($m in $root.FindAll([Windows.Automation.TreeScope]::Children, $isMenu)) { $names = @($m.FindAll([Windows.Automation.TreeScope]::Children, $isLine) | ForEach-Object { $_.Current.Name }); if ($names.Count) { break } }
  if ($names.Count) { break }; Start-Sleep -Milliseconds 500
}
"the menu says: " + ($names -join " | ")
if ($names.Count -gt 5) { "ok      a screen reader can read the lines of the menu ($($names.Count))" } else { "FAILED  a screen reader can read the lines of the menu ($($names.Count))" }
$plain = { param($t) ($t -replace "&", "").Trim() }
$there = @((New-Object -ComObject Shell.Application).NameSpace((Split-Path $File)).ParseName((Split-Path $File -Leaf)).Verbs() | ForEach-Object { & $plain $_.Name } | Where-Object { $_ })
"Windows says: " + ($there -join " | ")
$gone = @($there | Where-Object { $names -cnotcontains $_ })
if ($there.Count -gt 3 -and -not $gone.Count) { "ok      every line Windows offers is in Kept's menu ($($there.Count))" } else { "FAILED  every line Windows offers is in Kept's menu; missing: $($gone -join ', ')" }
