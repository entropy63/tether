# Installs the freshly built app on the CI Windows machine, runs it and records what
# can be checked without Bluetooth hardware: it starts, stays windowless, the
# settings window opens and is destroyed, memory and processor use, clean uninstall.
param([Parameter(Mandatory)][string]$Out)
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
}
'@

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
function Shot($name) {
  $h = SettingsWindow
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

$os = Get-CimInstance Win32_OperatingSystem
Say "Windows: $($os.Caption) $($os.Version). No Bluetooth hardware here."
$setup = Get-Item target/release/bundle/nsis/*-setup.exe
Say ("Installer: {0}, {1:N2} MB" -f $setup.Name, ($setup.Length / 1MB))
Start-Process $setup -ArgumentList '/S' -Wait
$exe = Join-Path $env:LOCALAPPDATA 'Tether\tether.exe'
Check 'silent per-user install puts the app in LocalAppData' (Test-Path $exe)

$cfg = Join-Path $env:APPDATA 'app.tether.pc\settings.json'
$log = Join-Path $env:LOCALAPPDATA 'app.tether.pc\logs\tether.log'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

# 1. Start as Windows would at sign-in.
Theme $false
Start-Process $exe -ArgumentList '--autostart'
Start-Sleep 30
Check 'running after 30 s' ([bool](Get-Process tether -ErrorAction SilentlyContinue))
Check 'no window at sign-in start' ((SettingsWindow) -eq [IntPtr]::Zero)
Check 'settings file written' (Test-Path $cfg)
$entry = (Get-ItemProperty $run -Name Tether -ErrorAction SilentlyContinue).Tether
Check 'start-with-Windows entry written for this user' ($entry -eq "`"$exe`" --autostart")
Check 'no machine-wide start entry' (-not (Get-ItemProperty ($run -replace '^HKCU', 'HKLM') -Name Tether -ErrorAction SilentlyContinue))
$idle = Measure-Tether 'no window, fresh start'
Check 'no window: under 60 MB private working set' ($idle.PrivateMB -lt 60)
Check 'no window: no web view processes' ($idle.Count -eq 1)
$before = (Get-Process tether).TotalProcessorTime
Start-Sleep 120
$cpu = ((Get-Process tether).TotalProcessorTime - $before).TotalSeconds
Say ("CPU   no window, 120 s of waiting: {0:N3} s of processor time ({1:N3}% of one core)" -f $cpu, ($cpu / 120 * 100))
Check 'no window: close to 0% processor' ($cpu -lt 0.5)

# 2. A second launch opens the settings window in the running app.
Start-Process $exe
Start-Sleep 15
Check 'second launch opens the settings window' ([Win]::IsWindowVisible((SettingsWindow)))
Check 'still a single Tether' (@(Get-Process tether).Count -eq 1)
Measure-Tether 'settings window open' | Out-Null
Shot 'settings-dark-no-phone'
[void][Win]::PostMessage((SettingsWindow), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
Start-Sleep 30
Check 'closing destroys the window' ((SettingsWindow) -eq [IntPtr]::Zero)
Check 'app keeps running after the window closes' ([bool](Get-Process tether -ErrorAction SilentlyContinue))
$after = Measure-Tether 'window closed again'
Check 'closed again: web view processes gone' ($after.Count -eq 1)
Check 'closed again: under 60 MB private working set' ($after.PrivateMB -lt 60)

# 3. A chosen phone that does not exist: exercises the real Windows Bluetooth calls.
Stop-Process -Name tether -Force; Start-Sleep 3
'{"audio":{"phone":{"id":"ci-no-such-device","name":"Test phone"},"auto_connect":true,"paused":false}}' | Set-Content $cfg -Encoding ascii
Theme $true
Start-Process $exe -ArgumentList '--autostart'
Start-Sleep 40
Check 'survives trying to connect to a phone that is not there' ([bool](Get-Process tether -ErrorAction SilentlyContinue))
Measure-Tether 'no window, retrying a missing phone' | Out-Null
Start-Process $exe
Start-Sleep 15
Shot 'settings-light-missing-phone'

Stop-Process -Name tether -Force; Start-Sleep 3
Check 'log written' (Test-Path $log)
Copy-Item $log (Join-Path $Out 'tether.log')
Check 'log holds no device name or id' (-not (Select-String -Path $log -Pattern 'Test phone|ci-no-such-device' -Quiet))

# 4. Uninstall.
Start-Process (Join-Path $env:LOCALAPPDATA 'Tether\uninstall.exe') -ArgumentList '/S' -Wait
Start-Sleep 10
Check 'uninstall removes the app' (-not (Test-Path $exe))
Check 'uninstall removes the start-with-Windows entry' (-not (Get-ItemProperty $run -Name Tether -ErrorAction SilentlyContinue))

if ($script:failed.Count) { throw "Failed checks: $($script:failed -join '; ')" }
