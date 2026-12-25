# Checks that run on a PC in daily use. See README.md.
param(
  [ValidateSet('upgrade', 'smoke', 'leftovers')][string]$Check = 'upgrade',
  [string]$Out = (Join-Path $PSScriptRoot "..\..\local-results\$Check"),
  [switch]$Yes,
  # Only remove what an unfinished run left behind.
  [switch]$Cleanup,
  # Only say whether a run would start here. Changes nothing.
  [switch]$Look,
  # The new build to check. 0.6.1 crashes at start on Windows. 0.6.2 and later are built with LLVM's tools.
  [ValidateSet('0.6.0', '0.6.1', '0.6.2', '0.7.0', '0.7.1', '0.8.0', '0.8.1', '0.9.0', '0.9.1', '0.9.2', '0.9.3', '0.9.4', '0.10.0', '0.10.1')][string]$Version = '0.6.0',
  # For -Check upgrade: the version updated from.
  [ValidateSet('0.1.0', '0.6.0', '0.6.2', '0.7.0', '0.7.1', '0.8.0', '0.8.1', '0.9.1', '0.9.2', '0.9.3', '0.9.4')][string]$From = '0.1.0'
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
$what = if ($Check -eq 'smoke') { 'the app tests' } else { "updating $From to $Version" }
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
# From 0.6.2 on a lost paste is a fault of Tether's, not a known one.
if ($Version -in '0.6.2', '0.7.0', '0.7.1', '0.8.0', '0.8.1', '0.9.0', '0.9.1', '0.9.2', '0.9.3', '0.9.4', '0.10.0', '0.10.1') { Check 'no paste was lost' ($script:lost.Count -eq 0) }
Say "DONE  failed: $($script:failed.Count), lost pastes: $($script:lost.Count)"
Say "Results: $($script:out)"
if ($script:failed.Count) { exit 1 }
