# Installs the freshly built app on the CI Windows machine, runs it and records what
# can be checked without Bluetooth hardware: it starts, the settings window opens
# and is destroyed, the clipboard history copies, pastes into a real window and keeps
# nothing readable on disk, speed, memory and processor use, Win+V, clean uninstall.
param([Parameter(Mandatory)][string]$Out, [string]$Order = 'target-last')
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

# Is the slow first opening with 5,000 items real or the build machine? The same
# trial, many times, taking the builds in turn on one machine. Each build runs as
# tether.exe from its own folder, so that only one of them is ever running.
# target-last: the paste target starts after the wait, as in the full check.
# target-first: it is already there.
$builds = [ordered]@{ 'history 0.2.0' = 'ci-results-clip'; 'phone 0.3.0' = 'ci-results-phone'; 'sync 0.4.0' = 'ci-results-sync' }
$exe = Join-Path $env:LOCALAPPDATA 'Tether\tether.exe'
$log = Join-Path $env:LOCALAPPDATA 'app.tether.pc\logs\tether.log'
$history = Join-Path $env:LOCALAPPDATA 'app.tether.pc\clipboard'
$copies = [ordered]@{}
foreach ($name in $builds.Keys) {
  $branch = $builds[$name]
  git fetch -q --depth 1 origin $branch 2>$null
  if ($LASTEXITCODE) { Say "SKIP  $name`: no $branch yet"; continue }
  $file = git ls-tree --name-only FETCH_HEAD | Where-Object { $_ -like '*-setup.exe' } | Select-Object -First 1
  if (-not $file) { Say "SKIP  $name`: no installer on $branch"; continue }
  $setup = Join-Path $env:RUNNER_TEMP $file
  cmd /c "git show FETCH_HEAD:$file > `"$setup`""
  Start-Process $setup -ArgumentList '/S' -Wait
  Start-Sleep 5; Stop-Tether
  $folder = Join-Path $env:RUNNER_TEMP $branch
  New-Item -ItemType Directory -Force $folder | Out-Null
  Copy-Item (Join-Path (Split-Path $exe) '*') $folder -Recurse -Force
  $copies[$name] = Join-Path $folder 'tether.exe'
  Say "BUILD $name from $branch`: $file, $(git log -1 --format=%s FETCH_HEAD)"
}
Remove-Item $history -Recurse -Force -ErrorAction SilentlyContinue
& target\release\examples\ci-tool.exe seed $history 5000 | ForEach-Object { Say "SEED  $_" }
if ($Order -eq 'target-first') { Start-Target }
foreach ($round in 1..4) {
  foreach ($name in $copies.Keys) {
    Start-Process $copies[$name] -ArgumentList '--autostart'
    Start-Sleep 160
    $running = @(Get-Process tether).Path | Select-Object -Unique
    if ($running -ne $copies[$name]) { Say "WRONG $running is running, not $name" }
    $before = (Measure-Tether 'before').PrivateMB
    if ($Order -eq 'target-last') { Start-Target }
    Focus-Target
    $seen = @(Select-String -Path $log -Pattern 'popup drawn in (\d+) ms').Count
    foreach ($i in 1..3) { Open-Popup -NoFocus | Out-Null; Press 'Esc'; Start-Sleep 3 }
    $drawn = @(Select-String -Path $log -Pattern 'popup drawn in (\d+) ms' | Select-Object -Skip $seen | ForEach-Object { [int]$_.Matches[0].Groups[1].Value })
    $after = (Measure-Tether 'after').PrivateMB
    Say ("TRY   {0}  round {1}  {2,-14} drawn {3} ms   private {4:N1} -> {5:N1} MB" -f $Order, $round, $name, ($drawn -join ', '), $before, $after)
    Stop-Tether
    if ($Order -eq 'target-last') { Stop-Process -Id $target.Id -Force; Start-Sleep 3 }
  }
}
