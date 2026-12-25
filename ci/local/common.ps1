# Shared by the checks that run on a PC in daily use. The rules they keep:
#  - refuse to start if Tether is installed, running or has data here;
#  - remove only what the run added, and only after that refusal check has passed;
#  - stop only processes the run started;
#  - press a key only while the Tether popup or the test's own window has the focus;
#  - photograph only the run's own windows;
#  - keep the clipboard in memory and put it back; never touch Windows' clipboard history;
#  - never restart Explorer, change the firewall, the network or the theme, or send power commands.

$ErrorActionPreference = 'Stop'
$script:root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$script:dir = Join-Path $env:LOCALAPPDATA 'Tether'
$script:exe = Join-Path $script:dir 'tether.exe'
$script:roaming = Join-Path $env:APPDATA 'app.tether.pc'
$script:local = Join-Path $env:LOCALAPPDATA 'app.tether.pc'
$script:cfg = Join-Path $script:roaming 'settings.json'
$script:log = Join-Path $script:local 'logs\tether.log'
$script:marker = Join-Path $env:LOCALAPPDATA 'tether-local-test.json'
$script:run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$script:adv = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$script:uninstallKeys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
$script:failed = @()
$script:lost = @()

function Say($t) { $t | Tee-Object -FilePath $script:report -Append | Write-Host }
function Check($name, $ok) { Say ("{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name)); if (-not $ok) { $script:failed += $name } }

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct LASTINPUT { public uint Size; public uint Time; }
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, IntPtr extra);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref LASTINPUT info);
}
'@

# ---- refusing, marking, removing ----------------------------------------------

# Every reason this PC must be left alone. Empty means the run may start.
function Find-Tether {
  $found = @()
  if (Get-Process tether -ErrorAction SilentlyContinue) { $found += 'a tether.exe is running' }
  foreach ($p in $script:dir, $script:roaming, $script:local) { if (Test-Path $p) { $found += "$p exists" } }
  if ((Get-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue).Tether) { $found += 'a start-with-Windows entry named Tether exists' }
  if (@(Get-ItemProperty $script:uninstallKeys -ErrorAction SilentlyContinue | Where-Object DisplayName -like 'Tether*').Count) { $found += 'Tether is listed as installed' }
  @($found)
}

function Start-Run($out, $what, [int]$minutes, [switch]$Yes) {
  New-Item -ItemType Directory -Force $out | Out-Null
  $script:out = (Resolve-Path $out).Path
  $script:report = Join-Path $script:out 'report.txt'
  $found = Find-Tether
  if (Test-Path $script:marker) { throw "An earlier test run did not finish. Run: run.ps1 -Cleanup" }
  if ($found.Count) { throw "Not starting, so nothing is touched: $($found -join '; ')." }
  Write-Host @"

Tether local test: $what, about $minutes minutes.
While it runs, leave this PC alone. It:
  - installs Tether for your user, starts and stops it, and uninstalls it at the end;
  - opens its windows and a small "Paste target" window, moves the mouse and presses keys
    (only while one of those windows has the focus; otherwise it stops);
  - uses the clipboard. What is on it now is kept in memory and put back at the end.
    Test copies are marked to stay out of Windows' clipboard history (Win+V), except one
    picture of the words "Invoice from the orchard", which may appear there.
It does not restart Explorer, change the firewall, network or theme, or sleep or shut down.
Do not open Tether yourself while it runs.

"@
  if (-not $Yes) { if ((Read-Host 'Type yes to start') -ne 'yes') { throw 'Not started.' } }
  $info = New-Object Win+LASTINPUT; $info.Size = 8
  # Started without the question above: make sure nobody is using the PC.
  if ($Yes -and [Win]::GetLastInputInfo([ref]$info)) {
    $idle = ([long][Environment]::TickCount - [long]$info.Time) / 1000
    if ($idle -ge 0 -and $idle -lt 60) { throw "The keyboard or mouse was used $([int]$idle) s ago. Try again when the PC is not in use." }
  }
  [void][Win]::SetProcessDPIAware()
  $script:started = Get-Date
  $script:work = Join-Path $env:TEMP ("tether-local-test-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
  New-Item -ItemType Directory -Force $script:work | Out-Null
  $letters = (Get-ItemProperty $script:adv -Name DisabledHotkeys -ErrorAction SilentlyContinue).DisabledHotkeys
  $pictures = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'Tether'
  # From here on this run owns any Tether it finds: the marker is what allows removing it.
  @{ work = $script:work; hadLetters = ($null -ne $letters); letters = $letters; hadPictures = (Test-Path $pictures) } |
    ConvertTo-Json | Set-Content $script:marker -Encoding UTF8
}

function Stop-Tether {
  Get-Process tether -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $script:exe } | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep 3
}

# Removes what a run added. Does nothing without the marker.
function Remove-Run {
  if (-not (Test-Path $script:marker)) { return }
  $was = Get-Content $script:marker -Raw | ConvertFrom-Json
  Stop-Tether
  $un = Join-Path $script:dir 'uninstall.exe'
  if (Test-Path $un) { Start-Process $un -ArgumentList '/S' -Wait; Start-Sleep 5 }
  foreach ($try in 1..3) {
    foreach ($p in $script:dir, $script:roaming, $script:local) {
      if (Test-Path $p) { Remove-Item $p -Recurse -Force -ErrorAction SilentlyContinue }
    }
    if (-not (Test-Path $script:local)) { break }
    Start-Sleep 5 # the web view may still be closing
  }
  Remove-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue
  if ($was.hadLetters) { Set-ItemProperty $script:adv -Name DisabledHotkeys -Value $was.letters -Type ExpandString }
  else { Remove-ItemProperty $script:adv -Name DisabledHotkeys -ErrorAction SilentlyContinue }
  if (-not $was.hadPictures) {
    $pictures = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'Tether'
    if (Test-Path $pictures) { Remove-Item $pictures -Recurse -Force -ErrorAction SilentlyContinue }
  }
  if ($was.work -and (Test-Path $was.work)) { Remove-Item $was.work -Recurse -Force -ErrorAction SilentlyContinue }
  $left = Find-Tether
  if ($left.Count) { Write-Host "NOT CLEANED: $($left -join '; '). Run: run.ps1 -Cleanup"; return }
  Remove-Item $script:marker -Force
}

# ---- the clipboard --------------------------------------------------------------

Add-Type -AssemblyName System.Windows.Forms, System.Drawing, UIAutomationClient, UIAutomationTypes -ErrorAction SilentlyContinue

# Kept in memory only, never written anywhere.
function Save-Clipboard {
  $now = [System.Windows.Forms.Clipboard]::GetDataObject()
  if (-not $now) { return $null }
  $kept = New-Object System.Windows.Forms.DataObject
  $any = $false
  foreach ($f in $now.GetFormats($false)) {
    try { $d = $now.GetData($f, $false); if ($null -ne $d) { $kept.SetData($f, $false, $d); $any = $true } } catch { }
  }
  if ($any) { return $kept }
  return $null
}
# Stays out of Windows' clipboard history and cloud. Tether keeps such a copy as private.
function Add-Marks($data) {
  foreach ($f in 'CanIncludeInClipboardHistory', 'CanUploadToCloudClipboard') {
    $data.SetData($f, $false, (New-Object System.IO.MemoryStream(, [byte[]](0, 0, 0, 0))))
  }
}
function Restore-Clipboard($kept) {
  if ($kept) { Add-Marks $kept; [System.Windows.Forms.Clipboard]::SetDataObject($kept, $true, 10, 100) }
  else { [System.Windows.Forms.Clipboard]::Clear() }
}
function Put-Clipboard($data, [switch]$Listed) {
  if (-not $Listed) { Add-Marks $data }
  [System.Windows.Forms.Clipboard]::SetDataObject($data, $true, 10, 100)
  Start-Sleep -Milliseconds 1200
}
function Copy-Text($text) { $d = New-Object System.Windows.Forms.DataObject; $d.SetText($text); Put-Clipboard $d }
# Waits until something is true, at most so long. Returns whether it became true.
function Wait-Until($seconds, [scriptblock]$what) {
  $w = [Diagnostics.Stopwatch]::StartNew()
  while ($w.Elapsed.TotalSeconds -lt $seconds) { if (& $what) { return $true }; Start-Sleep -Milliseconds 250 }
  return $false
}
function Copy-Picture([switch]$Listed) {
  $bmp = New-Object System.Drawing.Bitmap 320, 200
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::FromArgb(91, 77, 224)); $g.FillEllipse([System.Drawing.Brushes]::White, 60, 40, 200, 120); $g.Dispose()
  $d = New-Object System.Windows.Forms.DataObject; $d.SetImage($bmp); Put-Clipboard $d -Listed:$Listed
}
# Not marked: Tether does not read the words of a picture marked private.
function Copy-Words($words) {
  $bmp = New-Object System.Drawing.Bitmap 900, 240
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::White)
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
  $font = New-Object System.Drawing.Font 'Segoe UI', 30
  $g.DrawString($words, $font, [System.Drawing.Brushes]::Black, 30, 90)
  $font.Dispose(); $g.Dispose()
  $d = New-Object System.Windows.Forms.DataObject; $d.SetImage($bmp); Put-Clipboard $d -Listed
}
function Copy-Files([string[]]$paths) {
  $list = New-Object System.Collections.Specialized.StringCollection
  $list.AddRange($paths)
  $d = New-Object System.Windows.Forms.DataObject; $d.SetFileDropList($list); Put-Clipboard $d
}
function Clear-Board { [System.Windows.Forms.Clipboard]::Clear(); Start-Sleep -Milliseconds 500 }
function Board-Text { [System.Windows.Forms.Clipboard]::GetText() }
function Board-Image { $i = [System.Windows.Forms.Clipboard]::GetImage(); if ($i) { "$($i.Width)x$($i.Height)" } else { '' } }
function Board-Files { @([System.Windows.Forms.Clipboard]::GetFileDropList()) -join '|' }

# ---- windows, keys and the mouse, each with its guard ------------------------------

function Owner-Of($h) { $id = [uint32]0; [void][Win]::GetWindowThreadProcessId($h, [ref]$id); $id }
function Ours($h) { $h -ne [IntPtr]::Zero -and (Get-Process -Id (Owner-Of $h) -ErrorAction SilentlyContinue).Path -eq $script:exe }
function SettingsWindow { $h = [Win]::FindWindow([NullString]::Value, 'Tether settings'); if (Ours $h) { $h } else { [IntPtr]::Zero } }
function PopupWindow { $h = [Win]::FindWindow([NullString]::Value, 'Tether clipboard'); if (Ours $h) { $h } else { [IntPtr]::Zero } }
function PopupShown { $h = PopupWindow; $h -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($h) }
function TargetWindow {
  if (-not $script:target -or $script:target.HasExited) { return [IntPtr]::Zero }
  $h = [Win]::FindWindow([NullString]::Value, 'Paste target')
  if ($h -ne [IntPtr]::Zero -and (Owner-Of $h) -eq $script:target.Id) { $h } else { [IntPtr]::Zero }
}

# Only the window itself, whatever is in front of it.
function Shot($name, $h) {
  if ($h -eq [IntPtr]::Zero) { Say "NOTE  no window to photograph for $name"; return }
  $r = New-Object Win+RECT; [void][Win]::GetWindowRect($h, [ref]$r)
  if ($r.R -le $r.L -or $r.B -le $r.T) { return }
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $dc = $g.GetHdc()
  [void][Win]::PrintWindow($h, $dc, 2)
  $g.ReleaseHdc($dc)
  $bmp.Save((Join-Path $script:out "$name.png"))
  $g.Dispose(); $bmp.Dispose()
}

$script:VK = @{ Ctrl = 0x11; Alt = 0x12; Win = 0x5B; Enter = 0x0D; Esc = 0x1B; Down = 0x28; Space = 0x20; Del = 0x2E; A = 0x41; V = 0x56; Minus = 0xBD }
function Key([byte]$vk, [switch]$Up) {
  $flags = if ($Up) { 2 } else { 0 }
  if ($vk -in 0x5B, 0x28, 0x2E) { $flags = $flags -bor 1 }
  [Win]::keybd_event($vk, 0, $flags, [IntPtr]::Zero)
}
function Require-Focus($window, $who) {
  if ($window -eq [IntPtr]::Zero -or [Win]::GetForegroundWindow() -ne $window) {
    throw "Stopping: $who does not have the focus, so no key is pressed."
  }
}
function Send-Chord([byte[]]$keys) {
  foreach ($k in $keys) { Key $k; Start-Sleep -Milliseconds 15 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { Key $k -Up; Start-Sleep -Milliseconds 15 }
}
# A key for the popup.
function Press($name) { Require-Focus (PopupWindow) 'the Tether popup'; Send-Chord @([byte]$script:VK[$name]); Start-Sleep -Milliseconds 250 }
function Type-Text($text) {
  foreach ($c in $text.ToUpper().ToCharArray()) {
    Require-Focus (PopupWindow) 'the Tether popup'
    Send-Chord @($(if ($c -eq '-') { [byte]$script:VK.Minus } else { [byte][char]$c })); Start-Sleep -Milliseconds 40
  }
}
function Click-At($x, $y, $window) {
  $p = New-Object Win+POINT; $p.X = $x; $p.Y = $y
  if ([Win]::GetAncestor([Win]::WindowFromPoint($p), 2) -ne $window) { throw 'Stopping: another window is where the test would click.' }
  [void][Win]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 300
  [Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 700
}

# ---- the window pasted into --------------------------------------------------------

function Start-Target {
  $script:targetFile = Join-Path $script:work 'target.txt'
  Remove-Item $script:targetFile -ErrorAction SilentlyContinue
  $script:target = Start-Process powershell.exe -PassThru -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File',
    "`"$(Join-Path $script:root 'ci\local\target.ps1')`"", '-OutFile', "`"$script:targetFile`""
  foreach ($i in 1..100) { Start-Sleep -Milliseconds 200; if ((TargetWindow) -ne [IntPtr]::Zero) { break } }
  Start-Sleep 2
}
function Stop-Target { if ($script:target -and -not $script:target.HasExited) { Stop-Process -Id $script:target.Id -Force } }
# By a click on its title bar: it stays on top, and no key is pressed for this.
function Focus-Target {
  $h = TargetWindow
  if ($h -eq [IntPtr]::Zero) { throw 'Stopping: the test window is gone.' }
  if ([Win]::GetForegroundWindow() -ne $h) {
    $r = New-Object Win+RECT; [void][Win]::GetWindowRect($h, [ref]$r)
    Click-At ($r.L + 150) ($r.T + 15) $h
    Start-Sleep -Milliseconds 300
  }
  Require-Focus $h 'the test window'
}
function TargetText { if (Test-Path $script:targetFile) { "$(Get-Content $script:targetFile -Raw)" } else { '' } }
function Clear-Target {
  Focus-Target
  Require-Focus (TargetWindow) 'the test window'; Send-Chord @([byte]$script:VK.Ctrl, [byte]$script:VK.A)
  Require-Focus (TargetWindow) 'the test window'; Send-Chord @([byte]$script:VK.Del)
  Start-Sleep -Milliseconds 500
}
function Check-Text($name, $expected) {
  $got = (TargetText) -replace "`r", ''
  # Known fault: another program has the clipboard open just as Ctrl+V arrives. Counted apart.
  if (-not $got -and ((Board-Text) -replace "`r", "") -ceq $expected) { $script:lost += $name; Say "LOST  $name (the right text is on the clipboard, the paste did not land)"; return }
  Check $name ($got -ceq $expected)
  if ($got -cne $expected) { Say ("      wanted [{0}] got [{1}]" -f ($expected -replace "`n", '\n'), ($got -replace "`n", '\n')) }
}

# Presses the popup shortcut from the test window; returns the milliseconds it took.
function Open-Popup {
  if (PopupShown) { Say 'NOTE  the popup was still open'; Press 'Esc' }
  Focus-Target
  $keys = @([byte]$script:VK.Win, [byte]$script:VK.Alt, [byte]$script:VK.V)
  foreach ($k in $keys) { Key $k }
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  $ms = -1
  while ($watch.ElapsedMilliseconds -lt 3000) { if (PopupShown) { $ms = $watch.Elapsed.TotalMilliseconds; break } }
  [array]::Reverse($keys)
  foreach ($k in $keys) { Key $k -Up }
  Start-Sleep -Milliseconds 900
  return $ms
}
