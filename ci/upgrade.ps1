# Updating 0.1.0 straight to 0.6.0, both as delivered. Two ways: the new installer run
# silently over the old app, and the way a person does it, clicking through the
# installer while the old app runs.
param([Parameter(Mandatory)][string]$Old, [Parameter(Mandatory)][string]$New, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
# This script deletes Tether's data and stops every Tether. Only for a throwaway machine.
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Not for a PC in use: this would delete real Tether data. Use ci/local/run.ps1.' }
New-Item -ItemType Directory -Force $Out | Out-Null
$report = Join-Path $Out 'upgrade.txt'
$script:failed = @()
function Say($t) { $t | Tee-Object -FilePath $report -Append | Write-Host }
function Check($name, $ok) { Say ("{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name)); if (-not $ok) { $script:failed += $name } }

Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
}
'@

$config = Join-Path $env:APPDATA 'app.tether.pc\settings.json'
$log = Join-Path $env:LOCALAPPDATA 'app.tether.pc\logs\tether.log'
$dir = Join-Path $env:LOCALAPPDATA 'Tether'
$exe = Join-Path $dir 'tether.exe'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$uninstallKeys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'

function Entries { @(Get-ItemProperty $uninstallKeys -ErrorAction SilentlyContinue | Where-Object DisplayName -like 'Tether*') }
function RunEntry { (Get-ItemProperty $run -Name Tether -ErrorAction SilentlyContinue).Tether }
# Tether processes not started by another Tether (the picture reader is a child).
function Apps {
  $all = @(Get-CimInstance Win32_Process -Filter "Name='tether.exe'")
  @($all | Where-Object { $all.ProcessId -notcontains $_.ParentProcessId })
}
function Stop-Tether { Stop-Process -Name tether -Force -ErrorAction SilentlyContinue; Start-Sleep 3 }
function Shot($name) {
  $b = [System.Windows.Forms.SystemInformation]::VirtualScreen
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path (Resolve-Path $Out) "$name.png"))
  $g.Dispose(); $bmp.Dispose()
}
function Clip($op, $value) {
  $a = @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', 'ci/clip.ps1', '-Op', $op)
  if ($value) { $a += @('-Value', $value) }
  & powershell.exe @a
}
function Chord([byte[]]$keys) {
  foreach ($k in $keys) { [Win]::keybd_event($k, 0, $(if ($k -eq 0x5B) { 1 } else { 0 }), [IntPtr]::Zero); Start-Sleep -Milliseconds 15 }
  [array]::Reverse($keys)
  foreach ($k in $keys) { [Win]::keybd_event($k, 0, $(if ($k -eq 0x5B) { 3 } else { 2 }), [IntPtr]::Zero); Start-Sleep -Milliseconds 15 }
}

# Click through an installer as someone pressing Enter on each page would, without
# ticking anything: whatever is already chosen stays chosen.
function Click-Through($process, $label) {
  $wanted = '^(Next|Install|Uninstall|OK|Yes|Finish)\b'
  $end = (Get-Date).AddMinutes(3)
  $page = 0
  while (-not $process.HasExited -and (Get-Date) -lt $end) {
    Start-Sleep 2
    $names = @(Get-Process | Where-Object { $_.Id -eq $process.Id -or $_.ProcessName -like 'Un_*' -or $_.ProcessName -like 'Au_*' } | ForEach-Object Id)
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll('Children', [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($w in $windows) {
      if ($names -notcontains $w.Current.ProcessId) { continue }
      $buttons = @($w.FindAll('Descendants', (New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ControlTypeProperty), ([System.Windows.Automation.ControlType]::Button))))
      $b = $buttons | Where-Object { $_.Current.IsEnabled -and ($_.Current.Name -replace '&') -match $wanted } | Select-Object -First 1
      if ($b) {
        $page++
        Shot "$label-$page"
        Say "      pressed '$($b.Current.Name -replace '&')' in '$($w.Current.Name)'"
        try { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() } catch { Say "      (could not press it: $($_.Exception.Message))" }
        break
      }
    }
  }
  if (-not $process.HasExited) { Shot "$label-stuck"; $process.Kill(); return $false }
  return $true
}

function Remove-All {
  Stop-Tether
  $un = Join-Path $dir 'uninstall.exe'
  if (Test-Path $un) { Start-Process $un -ArgumentList '/S' -Wait; Start-Sleep 5 }
  Remove-Item $dir, (Join-Path $env:APPDATA 'app.tether.pc'), (Join-Path $env:LOCALAPPDATA 'app.tether.pc') -Recurse -Force -ErrorAction SilentlyContinue
  Remove-ItemProperty $run -Name Tether -ErrorAction SilentlyContinue
}

function Upgrade($label, [bool]$autostart, [bool]$byHand) {
  Say ""
  Say "== $label"
  Remove-All
  Start-Process (Resolve-Path $Old).Path -ArgumentList '/S' -Wait
  Check "0.1.0 is installed" ((Test-Path $exe) -and (Entries).Count -eq 1 -and (Entries)[0].DisplayVersion -eq '0.1.0')

  # Every setting changed, in a file written by 0.1.0's own code.
  $wanted = Get-Content ci/fixtures/settings-0.1.0.json -Raw | ConvertFrom-Json
  $wanted.start_with_windows = $autostart
  New-Item -ItemType Directory -Force (Split-Path $config) | Out-Null
  [IO.File]::WriteAllText($config, ($wanted | ConvertTo-Json -Depth 5))
  Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 12
  Check "0.1.0 runs and reads the changed settings" ((Apps).Count -eq 1 -and (Get-Content $log -Raw) -match 'settings: Loaded')
  Check "0.1.0 sets start with Windows as chosen" ([bool](RunEntry) -eq $autostart)
  $before = (Get-Content $log).Count

  # Update with the old app still running.
  if ($byHand) {
    $p = Start-Process (Resolve-Path $New).Path -PassThru
    Check "the installer can be clicked through" (Click-Through $p $label)
  } else {
    Start-Process (Resolve-Path $New).Path -ArgumentList '/S' -Wait
  }
  Start-Sleep 8
  $started = @(Apps).Count
  Say "NOTE  Tether processes right after installing: $started"
  if (-not $started) { Start-Process $exe -ArgumentList '--autostart' }
  Start-Sleep 15

  $entries = Entries
  Check "one Tether is installed, and it is 0.6.0" ($entries.Count -eq 1 -and $entries[0].DisplayVersion -eq '0.6.0' -and (Get-Item $exe).VersionInfo.ProductVersion -like '0.6.0*')
  $apps = Apps
  Check "one Tether is running, from the install folder" (@($apps).Count -eq 1 -and @($apps)[0].ExecutablePath -eq $exe)
  $new = @(Get-Content $log | Select-Object -Skip $before)
  Check "0.6.0 started and read the settings" (($new -match 'Tether 0\.6\.0 starting') -and ($new -match 'settings: Loaded') -and -not (Test-Path "$config.bad"))
  $now = Get-Content $config -Raw | ConvertFrom-Json
  Check "the chosen phone is kept" ($now.audio.phone.id -ceq $wanted.audio.phone.id -and $now.audio.phone.name -ceq $wanted.audio.phone.name)
  Check "auto connect and pause are kept" ($now.audio.auto_connect -eq $wanted.audio.auto_connect -and $now.audio.paused -eq $wanted.audio.paused)
  Check "start with Windows is kept in the settings" ($now.start_with_windows -eq $autostart)
  $entry = RunEntry
  Say "NOTE  start entry: $entry"
  if ($autostart) { Check "the start with Windows entry points at the installed app" ($entry -eq "`"$exe`" --autostart") }
  else { Check "there is no start with Windows entry" (-not $entry) }

  # A new part: two copies, then the older one fetched back from the history.
  Clip 'set-text' 'upgrade-first-copy' | Out-Null; Start-Sleep 2
  Clip 'set-text' 'second-copy' | Out-Null; Start-Sleep 2
  Chord @([byte]0x5B, [byte]0x12, [byte]0x56); Start-Sleep 3 # Win+Alt+V
  $popup = [Win]::FindWindow([NullString]::Value, 'Tether clipboard')
  Check "the clipboard popup opens" ($popup -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($popup))
  Shot "$label-popup"
  foreach ($c in 'UPGRADE'.ToCharArray()) { Chord @([byte][char]$c); Start-Sleep -Milliseconds 60 }
  Start-Sleep 1; Chord @([byte]0x0D); Start-Sleep 2
  Check "an earlier copy comes back from the history" (((Clip 'get-text') -join '') -ceq 'upgrade-first-copy')
  Copy-Item $log (Join-Path $Out "$label-tether.log") -Force
}

try {
  Upgrade 'silent-autostart-on' $true $false
  Upgrade 'silent-autostart-off' $false $false
  Upgrade 'by-hand-autostart-on' $true $true
  Upgrade 'by-hand-autostart-off' $false $true
} finally {
  Remove-All
}
Say "DONE  failed: $($script:failed.Count)"
if ($script:failed.Count) { throw "Failed checks: $($script:failed -join '; ')" }
