# Tries the clipboard history on a real Windows desktop: copies things, presses Windows + V, pastes, and prints pictures
# of the window into the log as text.
param([string]$Exe = ".\Kept.exe")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing, System.Security
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class C {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, IntPtr t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
"@
[C]::SetProcessDPIAware() | Out-Null
$fails = 0
function Check($ok, $what) { if ($ok) { "ok      $what" } else { "FAILED  $what"; $script:fails++ } }
function Shot($name) {
  $b = New-Object Drawing.Bitmap 1024, 720
  $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
  $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
  "SHOT $name " + [Convert]::ToBase64String($m.ToArray())
}
function Keys($k, $wait = 600) { [Windows.Forms.SendKeys]::SendWait($k); Start-Sleep -Milliseconds $wait }
function Tap($keys) { foreach ($k in $keys) { [C]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds 60 }; [array]::Reverse($keys); foreach ($k in $keys) { [C]::keybd_event($k, 0, 2, 0); Start-Sleep -Milliseconds 60 } }
function Panel { [C]::FindWindow("KeptClip", [IntPtr]::Zero) }
function Open { Tap @(0x5B, 0x56); Start-Sleep 3 }
function Seen { [C]::IsWindowVisible((Panel)) }
# Runs on a thread of the kind the clipboard of Windows wants.
function Sta($code) {
  $ps = [PowerShell]::Create(); $ps.Runspace = [RunspaceFactory]::CreateRunspace(); $ps.Runspace.ApartmentState = "STA"; $ps.Runspace.Open()
  $ps.AddScript("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $code").Invoke(); $ps.Runspace.Close(); Start-Sleep -Milliseconds 1500
}
function Copy-Text($t) { Sta "[Windows.Forms.Clipboard]::SetText('$t')" }
function Pasted { Sta "`$global:got = [Windows.Forms.Clipboard]::GetText(); [IO.File]::WriteAllText('C:\Clip\got.txt', `$global:got)"; Get-Content C:\Clip\got.txt -Raw }
function Settings($lines) { [IO.File]::WriteAllLines("$env:LOCALAPPDATA\Kept\settings.txt", @("clipboard=1") + $lines) }
# What the history holds on disk, read the way only this Windows account can.
function Held {
  $raw = [IO.File]::ReadAllBytes("$env:LOCALAPPDATA\Kept\clipboard\list.bin")
  [Text.Encoding]::UTF8.GetString([Security.Cryptography.ProtectedData]::Unprotect($raw, $null, "CurrentUser"))
}

"Windows " + [Environment]::OSVersion.Version
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Kept", C:\Clip | Out-Null
"a" | Set-Content C:\Clip\Logo.ai; "b" | Set-Content C:\Clip\Brief.pdf
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize AppsUseLightTheme 1 -ErrorAction SilentlyContinue
Settings @()
Start-Process $Exe "--clip"; Start-Sleep 4
Check ((Panel) -ne [IntPtr]::Zero -and -not (Seen)) "the helper for the clipboard waits unseen"

Copy-Text "alpha one"
Copy-Text "Tr0ub4dor&3xyz"
Copy-Text "The brief for the new logo: three directions, two rounds of changes, and the final files as AI, PDF and PNG by Thursday."
Sta "[Windows.Forms.Clipboard]::SetText([string][char]0x0634 + [char]0x0639 + [char]0x0627 + [char]0x0631 + ' ' + [char]0x0645 + [char]0x0634 + [char]0x064A + [char]0x062F)"
Sta "`$b = New-Object Drawing.Bitmap 640, 360; `$g = [Drawing.Graphics]::FromImage(`$b); `$g.Clear([Drawing.Color]::FromArgb(217,119,87)); `$g.FillEllipse([Drawing.Brushes]::White, 220, 80, 200, 200); [Windows.Forms.Clipboard]::SetImage(`$b)"
Sta "`$l = New-Object Collections.Specialized.StringCollection; `$l.Add('C:\Clip\Logo.ai') | Out-Null; `$l.Add('C:\Clip\Brief.pdf') | Out-Null; [Windows.Forms.Clipboard]::SetFileDropList(`$l)"
Copy-Text "beta two"
Start-Sleep 2

$n = Start-Process notepad -PassThru; Start-Sleep 5; $n.Refresh()
[C]::MoveWindow($n.MainWindowHandle, 40, 40, 700, 500, $true) | Out-Null; [C]::SetForegroundWindow($n.MainWindowHandle) | Out-Null; Start-Sleep 1
Keys "pre "
Open; Shot "clip"
Check (Seen) "Windows + V opens Kept's clipboard history"
Check ([C]::GetForegroundWindow() -eq (Panel)) "it has the keyboard"
Keys "{DOWN}"; Keys "{DOWN}"; Keys "{DOWN}"; Keys "{DOWN}"; Keys "{DOWN}"; Shot "clip-chosen"
Keys "{ENTER}" 2500
Check (-not (Seen)) "it closes after a choice"
Check ((Pasted) -eq "alpha one") "the chosen entry is on the clipboard: $(Pasted)"
[C]::SetForegroundWindow($n.MainWindowHandle) | Out-Null; Start-Sleep 1; Keys "^a"; Keys "^c" 1500
Check ((Pasted) -eq "pre alpha one") "and it was pasted where the typing was: $(Pasted)"
Shot "clip-pasted"

Open; $open = Seen; Tap @(0x5B, 0x56); Start-Sleep 2
Check ($open -and -not (Seen)) "Windows + V again closes it"
Open; Keys "brief" 1500; Shot "clip-search"; Keys "{ESC}"; Keys "{ESC}" 1500
Check (-not (Seen)) "Esc closes it"
Open; Keys "{TAB}"; Keys "{TAB}"; Keys "{TAB}" 1500; Shot "clip-pictures"
Keys "^p" 1500; Keys "+{TAB}"; Keys "+{TAB}" 1500; Shot "clip-pinned"; Keys "{ESC}" 1500
Open; Keys "beta" 1200; Keys "{DELETE}" 1500; Keys "{ESC}"; Keys "{ESC}" 1500

# A copied file that is a picture shows the picture, and the emoji tab types into the window.
Sta "`$b = New-Object Drawing.Bitmap 900, 500; `$g = [Drawing.Graphics]::FromImage(`$b); `$g.Clear([Drawing.Color]::FromArgb(40,90,160)); `$g.FillRectangle([Drawing.Brushes]::Gold, 100, 100, 300, 300); `$b.Save('C:\Clip\Poster.png'); `$l = New-Object Collections.Specialized.StringCollection; `$l.Add('C:\Clip\Poster.png') | Out-Null; [Windows.Forms.Clipboard]::SetFileDropList(`$l)"
Open; Start-Sleep 2; Shot "clip-file-picture"; Keys "{ESC}" 1500
[C]::SetForegroundWindow($n.MainWindowHandle) | Out-Null; Start-Sleep 1
Open; Keys "+{TAB}" 1500; Shot "clip-emoji"; Keys "{RIGHT}"; Keys "{DOWN}" 1000; Keys "fire" 1500; Shot "clip-emoji-search"
Keys "{ESC}"; Keys "red heart" 1500; Keys "{ENTER}" 2500
Check (-not (Seen)) "choosing an emoji closes the window"
Keys "^a"; Keys "^c" 1500
Check ((Pasted).Contains([string][char]0x2764)) "the emoji is typed where the typing was: $(Pasted)"
Open; Keys "+{TAB}" 1500; Shot "clip-emoji-recent"; Keys "{ESC}" 1500

# Every look of Kept reaches it.
Settings @("dark=1"); Open; Shot "clip-dark"; Keys "{ESC}" 1200
Settings @("style=1", "dark=0", "palette=2", "font=Georgia", "text=110", "accent=BE3A5F"); Open; Shot "clip-sand"; Keys "{ESC}" 1200
Settings @("style=1", "dark=1", "palette=7"); Open; Shot "clip-midnight"; Keys "{ESC}" 1200
Settings @("language=ar"); Open; Shot "clip-arabic"; Keys "{ESC}" 1200
Settings @("language=ar", "dark=1", "palette=4"); Open; Keys "{TAB}"; Keys "{TAB}" 1200; Shot "clip-arabic-dark"; Keys "{ESC}" 1200

Start-Sleep 3 # so that it is written
$raw = [Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes("$env:LOCALAPPDATA\Kept\clipboard\list.bin"))
Check (-not $raw.Contains("alpha one")) "the file on disk is not readable text"
$held = Held
Check ($held.Contains("alpha one") -and $held.Contains("new logo")) "the history is kept for the next sign-in"
Check (-not $held.Contains("Tr0ub4dor")) "what looks like a password is left out"
Check (-not $held.Contains("beta two")) "Delete removes an entry"
Check ($held -match "(?m)^f \d+ 0 - \d+\r?\nC:\\Clip\\Logo\.ai") "copied files are kept as files"
Check ($held -match "(?m)^i \d+ 1 [0-9a-f]{24} \d+\r?\n640 × 360") "a copied picture is kept, and Ctrl+P pins it"
Check (@(Get-ChildItem "$env:LOCALAPPDATA\Kept\clipboard\*.thumb").Count -eq 1) "with a small picture for the list"

"memory " + [int]((Get-Process Kept | Select-Object -First 1).WorkingSet64 / 1MB) + " MB"
[IO.File]::WriteAllLines("$env:LOCALAPPDATA\Kept\settings.txt", @("clipboard=0")); [C]::PostMessage((Panel), 0x8004, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Start-Sleep 3
Check ((Panel) -eq [IntPtr]::Zero) "turned off, the helper ends and Windows + V is Windows' own again"
"$fails failed"
if ($fails) { exit 1 }
