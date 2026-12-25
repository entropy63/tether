# What Tether and its web view helpers hold in memory, one line for each process.
# Reads only. With -Settings it also opens the settings window and closes it again,
# as a person would, and measures before, during and after.
#
#   powershell -ExecutionPolicy Bypass -File memory.ps1 -Label "as found"
#   powershell -ExecutionPolicy Bypass -File memory.ps1 -Settings
#
# "private" is what Task Manager calls Memory. "commit" is memory set aside, much of
# it never touched, and is always the larger number.
param([string]$Label = 'now', [switch]$Settings)
$ErrorActionPreference = 'Stop'

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class TetherWin {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
}
'@
function SettingsWindow { [TetherWin]::FindWindow([NullString]::Value, 'Tether settings') }

function Kind($line) {
  if ($line -notmatch '--type=([\w-]+)') { return $(if ($line -match 'msedgewebview2') { 'browser' } else { 'tether' }) }
  $type = $Matches[1]
  if ($type -eq 'utility' -and $line -match '--utility-sub-type=([\w.]+)') { $type = 'utility ' + $Matches[1].Split('.')[-1] }
  $type
}

function Measure-Tether($label) {
  $all = Get-CimInstance Win32_Process
  $ids = @($all | Where-Object Name -eq 'tether.exe' | ForEach-Object ProcessId)
  if (-not $ids.Count) { Write-Host 'Tether is not running.'; exit 1 }
  # Tether itself and everything it started.
  do { $more = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId); $ids += $more } while ($more.Count)
  $counters = Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess }
  $rows = foreach ($p in $all | Where-Object { $ids -contains $_.ProcessId }) {
    [pscustomobject]@{
      pid = $p.ProcessId
      kind = Kind $p.CommandLine
      private = [math]::Round((($counters | Where-Object IDProcess -eq $p.ProcessId).WorkingSetPrivate) / 1MB, 1)
      commit = [math]::Round($p.PrivatePageCount / 1MB, 1)
    }
  }
  Write-Host ""
  Write-Host ("== {0}: {1} processes, private {2:N1} MB, commit {3:N1} MB; settings window {4}" -f $label, @($rows).Count,
    ($rows | Measure-Object private -Sum).Sum, ($rows | Measure-Object commit -Sum).Sum,
    $(if ((SettingsWindow) -eq [IntPtr]::Zero) { 'closed' } else { 'open' }))
  $rows | Sort-Object kind, pid | Format-Table -AutoSize | Out-String | Write-Host
}

if (-not $Settings) { Measure-Tether $Label; exit 0 }

Measure-Tether 'before opening settings'
$exe = (Get-Process tether | Select-Object -First 1).Path
Start-Process $exe
Start-Sleep 15
Measure-Tether 'settings open'
[void][TetherWin]::PostMessage((SettingsWindow), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # close
Start-Sleep 60
Measure-Tether 'settings closed for 60 s'
