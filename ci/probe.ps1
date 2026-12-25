# Installs the freshly built app on the CI Windows machine, runs it and records what
# can be checked without Bluetooth hardware: it starts, the settings window opens
# and is destroyed, the clipboard history copies, pastes into a real window and keeps
# nothing readable on disk, speed, memory and processor use, Win+V, clean uninstall.
param([Parameter(Mandatory)][string]$Out, [string]$Variant = 'as-is')
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$report = Join-Path $Out 'smoke.txt'
$script:failed = @()
function Say($t) { $t | Tee-Object -FilePath $report -Append | Write-Host }
function Check($name, $ok) { Say ("{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name)); if (-not $ok) { $script:failed += $name } }

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@

[void][Win]::SetProcessDPIAware()
function Stop-Tether { Stop-Process -Name tether -Force -ErrorAction SilentlyContinue; Start-Sleep 3 }
function SettingsWindow { [Win]::FindWindow([NullString]::Value, 'Tether settings') }
# Tether itself plus every process it started (the web view runs as child processes).
function Tree {
  $all = Get-CimInstance Win32_Process
  $ids = @($all | Where-Object Name -eq 'tether.exe' | ForEach-Object ProcessId)
  do { $more = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId); $ids += $more } while ($more.Count)
  if ($ids.Count) { Get-Process -Id $ids -ErrorAction SilentlyContinue }
}
function Measure-Tether($label) {
  $p = @(Tree)
  $priv = (Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $p.Id -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
  $ws = ($p | Measure-Object WorkingSet64 -Sum).Sum
  $commit = ($p | Measure-Object PrivateMemorySize64 -Sum).Sum
  Say ("MEM   {0}: {1} process(es), private working set {2:N1} MB, working set {3:N1} MB, commit {4:N1} MB" -f $label, $p.Count, ($priv / 1MB), ($ws / 1MB), ($commit / 1MB))
  return @{ Count = $p.Count; PrivateMB = $priv / 1MB }
}
function Shot($name, $h = (SettingsWindow)) {
  $r = New-Object Win+RECT
  [void][Win]::SetForegroundWindow($h); Start-Sleep 1
  [void][Win]::GetWindowRect($h, [ref]$r)
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path (Resolve-Path $Out) "$name.png"))
  $g.Dispose(); $bmp.Dispose()
}
function Theme($light) {
  $k = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
  New-Item -Path $k -Force | Out-Null
  Set-ItemProperty $k AppsUseLightTheme ([int]$light) -Type DWord
}

# ---- keys, the popup and the paste target -----------------------------------
$VK = @{ Ctrl = 0x11; Shift = 0x10; Alt = 0x12; Win = 0x5B; Enter = 0x0D; Esc = 0x1B; Down = 0x28; Space = 0x20; Del = 0x2E; A = 0x41; V = 0x56 }
function Key([byte]$vk, [switch]$Up) {
  $flags = if ($Up) { 2 } else { 0 }
  if ($vk -in 0x5B, 0x28, 0x2E) { $flags = $flags -bor 1 } # extended keys
  [Win]::keybd_event($vk, 0, $flags, [IntPtr]::Zero)
}
function Chord([byte[]]$keys) {
  foreach ($k in $keys) { Key $k; Start-Sleep -Milliseconds 15 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { Key $k -Up; Start-Sleep -Milliseconds 15 }
}
function Press($name) { Chord @([byte]$VK[$name]); Start-Sleep -Milliseconds 250 }
function Type-Text($text) { foreach ($c in $text.ToUpper().ToCharArray()) { Chord @([byte][char]$c); Start-Sleep -Milliseconds 40 } }
function PopupWindow { [Win]::FindWindow([NullString]::Value, 'Tether clipboard') }
function PopupShown { $h = PopupWindow; $h -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($h) }
function Clip($op, $value) {
  $a = @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', 'ci/clip.ps1', '-Op', $op)
  if ($value) { $a += @('-Value', $value) }
  & powershell.exe @a
}
function Copy-Item-Text($op, $value) { Clip $op $value | Out-Null; Start-Sleep -Milliseconds 1200 }

$targetFile = Join-Path $env:RUNNER_TEMP 'tether-target.txt'
function Start-Target {
  Remove-Item $targetFile -ErrorAction SilentlyContinue
  $script:target = Start-Process powershell.exe -PassThru -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', 'ci/target.ps1', '-OutFile', "`"$targetFile`""
  foreach ($i in 1..100) { Start-Sleep -Milliseconds 200; if ((TargetWindow) -ne [IntPtr]::Zero) { break } }
  Start-Sleep 2
}
function TargetWindow { [Win]::FindWindow([NullString]::Value, 'Paste target') }
function Check-Text($name, $expected) {
  $got = (TargetText) -replace "`r", ''
  Check $name ($got -ceq $expected)
  if ($got -cne $expected) { Say ("      wanted [{0}] got [{1}]" -f ($expected -replace "`n", '\n'), ($got -replace "`n", '\n')) }
}
function Focus-Target {
  # A tap on Alt lets this script move the focus.
  Chord @([byte]$VK.Alt); [void][Win]::SetForegroundWindow((TargetWindow)); Chord @([byte]$VK.Alt)
  Start-Sleep -Milliseconds 400
}
function TargetText { if (Test-Path $targetFile) { [string](Get-Content $targetFile -Raw) } else { '' } }
function Clear-Target { Focus-Target; Chord @([byte]$VK.Ctrl, [byte]$VK.A); Press 'Del'; Start-Sleep -Milliseconds 500 }

# Presses the shortcut and waits for the popup; returns the milliseconds it took.
function Open-Popup($keys = @([byte]$VK.Win, [byte]$VK.Alt, [byte]$VK.V), [switch]$NoFocus) {
  # A popup left open would be toggled shut by the shortcut.
  if (PopupShown) { Say 'NOTE  the popup was still open'; Press 'Esc' }
  if (-not $NoFocus) { Focus-Target }
  foreach ($k in $keys) { Key $k }
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  $ms = -1
  while ($watch.ElapsedMilliseconds -lt 3000) { if (PopupShown) { $ms = $watch.Elapsed.TotalMilliseconds; break } }
  [array]::Reverse($keys)
  foreach ($k in $keys) { Key $k -Up }
  Start-Sleep -Milliseconds 900
  return $ms
}

# What does the awake popup cost, and can the web view be made smaller?
$log = Join-Path $env:LOCALAPPDATA 'app.tether.pc\logs\tether.log'
$history = Join-Path $env:LOCALAPPDATA 'app.tether.pc\clipboard'
$exe = Join-Path (Get-Location) 'target\release\tether.exe'
function Cpu { (@(Tree) | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum }
function Private { (Measure-Tether 'x').PrivateMB }
function Parts {
  $ids = @(Tree).Id
  $priv = @{}; Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess } | ForEach-Object { $priv[[int]$_.IDProcess] = $_.WorkingSetPrivate }
  (Get-CimInstance Win32_Process | Where-Object { $ids -contains $_.ProcessId } | ForEach-Object {
    $type = if ($_.CommandLine -match '--type=([\w-]+)') { $Matches[1] } elseif ($_.Name -eq 'tether.exe') { 'tether' } else { 'browser' }
    if ($_.CommandLine -match '--utility-sub-type=([\w.]+)') { $type = $Matches[1] -replace '.*\.', '' }
    '{0} {1:N1}' -f $type, ($priv[[int]$_.ProcessId] / 1MB) }) -join ', '
}
function Drawn($skip) { @(Select-String -Path $log -Pattern 'popup drawn in (\d+) ms' | Select-Object -Skip $skip | ForEach-Object { [int]$_.Matches[0].Groups[1].Value }) }
function Seen { @(Select-String -Path $log -Pattern 'popup drawn in (\d+) ms' -ErrorAction SilentlyContinue).Count }
Remove-Item $history -Recurse -Force -ErrorAction SilentlyContinue
& target\release\examples\ci-tool.exe seed $history 5000 | ForEach-Object { Say "SEED  $_" }
foreach ($round in 1..4) {
  Start-Process $exe -ArgumentList '--autostart'
  Start-Sleep 45
  $early = Private
  Say ("TRY   {0} round {1} parts at 45 s: {2}" -f $Variant, $round, (Parts))
  Start-Target
  Focus-Target
  $seen = Seen
  foreach ($i in 1..3) { Open-Popup -NoFocus | Out-Null; if ($i -eq 3 -and $round -eq 1) { Shot "popup-$Variant" (PopupWindow) }; Press 'Esc'; Start-Sleep 3 }
  $first = Drawn $seen
  Start-Sleep 30
  $used = Private
  $cpu0 = Cpu; Start-Sleep 150; $cpu = (Cpu) - $cpu0
  $idle = Private
  Say ("TRY   {0} round {1} parts idle: {2}" -f $Variant, $round, (Parts))
  Focus-Target
  $seen = Seen
  Open-Popup -NoFocus | Out-Null; Press 'Esc'; Start-Sleep 3
  $later = Drawn $seen
  Say ("TRY   {0} round {1}: first {2} ms; after idle {3} ms; private MB at 45 s {4:N1}, after use {5:N1}, after idle {6:N1}; cpu {7:N3} s in 150 s" -f $Variant, $round, ($first -join ', '), ($later -join ', '), $early, $used, $idle, $cpu)
  Start-Process $exe; Start-Sleep 8
  if ($round -eq 1) { Shot "settings-$Variant" }
  Stop-Tether
  Stop-Process -Id $target.Id -Force; Start-Sleep 3
}
