# Checks that run on a PC in daily use. See README.md.
param(
  [ValidateSet('upgrade', 'smoke')][string]$Check = 'upgrade',
  [string]$Out = (Join-Path $PSScriptRoot "..\..\local-results\$Check"),
  [switch]$Yes,
  # Only remove what an unfinished run left behind.
  [switch]$Cleanup,
  # Only say whether a run would start here. Changes nothing.
  [switch]$Look,
  # The new build to check. 0.6.1 was built on Linux and has never run on Windows.
  [ValidateSet('0.6.0', '0.6.1')][string]$Version = '0.6.0'
)
if ($PSVersionTable.PSVersion.Major -ne 5) { throw 'Use Windows PowerShell (powershell.exe), not pwsh.' }
. (Join-Path $PSScriptRoot 'common.ps1')

if ($Look) {
  $found = @(Find-Tether)
  if (Test-Path $script:marker) { 'An unfinished earlier run: run with -Cleanup.' }
  elseif ($found.Count) { "Would not start: $($found -join '; ')." }
  else { 'Would start.' }
  return
}
if ($Cleanup) {
  if (-not (Test-Path $script:marker)) { 'Nothing to clean: no unfinished run.'; return }
  Remove-Run; return
}

$minutes = if ($Check -eq 'smoke') { 20 } else { 10 }
$what = if ($Check -eq 'smoke') { 'the app tests' } else { "updating 0.1.0 to $Version" }
Start-Run $Out $what $minutes -Yes:$Yes
$board = $null
$saved = $false
try {
  $board = Save-Clipboard
  $saved = $true
  Say "Windows: $((Get-CimInstance Win32_OperatingSystem).Caption) $([Environment]::OSVersion.Version)"
  . (Join-Path $PSScriptRoot "$Check.ps1")
} catch {
  Say "STOPPED  $($_.Exception.Message)"
  Say "         at $($_.InvocationInfo.ScriptName | Split-Path -Leaf):$($_.InvocationInfo.ScriptLineNumber)"
  $script:failed += 'the run did not finish'
} finally {
  Stop-Target
  Remove-Run
  # After Tether has stopped, so that it does not take the old content into a history.
  if ($saved) { try { Restore-Clipboard $board } catch { Say "NOTE  the clipboard could not be put back: $($_.Exception.Message)" } }
}
Say "DONE  failed: $($script:failed.Count)"
Say "Results: $($script:out)"
if ($script:failed.Count) { exit 1 }
