# Installs, starts, uses and silently uninstalls 0.6.0, 0.8.0 and 0.8.1, and lists what each leaves
# behind by its own uninstaller. Run it through run.ps1 -Check leftovers.
function Left {
  $out = @()
  foreach ($p in $script:dir, $script:roaming, $script:local) {
    if (Test-Path $p) {
      $base = Split-Path $p -Parent
      $out += "folder $(Split-Path $p -Leaf) in $(Split-Path $base -Leaf)"
      Get-ChildItem $p -Force | ForEach-Object { $out += "  $(Split-Path $p -Leaf)\$($_.Name)" }
    }
  }
  foreach ($k in 'HKCU:\Software\app.tether.pc', 'HKCU:\Software\tether', 'HKCU:\Software\app', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Tether') { if (Test-Path $k) { $out += "key $k" } }
  if ((Get-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue).Tether) { $out += 'start entry Tether' }
  foreach ($f in 'Desktop', 'Programs', 'Startup') { Get-ChildItem ([Environment]::GetFolderPath($f)) -Filter 'Tether*' -ErrorAction SilentlyContinue | ForEach-Object { $out += "$f\$($_.Name)" } }
  if (Get-Process tether -ErrorAction SilentlyContinue) { $out += 'a running tether.exe' }
  $out
}
$lists = @{}
foreach ($v in '0.6.0', '0.8.0', '0.8.1') {
  Start-Process (Join-Path $script:root "ci\fixtures\Tether_$($v)_x64-setup.exe") -ArgumentList '/S' -Wait
  Say "$v installs: $((Get-ChildItem $script:dir | ForEach-Object { '{0} ({1:N0} KB)' -f $_.Name, ($_.Length / 1KB) }) -join ', ')"
  Start-Process $script:exe -ArgumentList '--autostart'
  [void](Wait-Until 15 { (Test-Path $script:log) -and (Select-String -Path $script:log -Pattern 'popup asleep' -Quiet) })
  Copy-Text 'left-behind-test'
  # Uninstalled while it runs, as a person might.
  Start-Process (Join-Path $script:dir 'uninstall.exe') -ArgumentList '/S' -Wait
  [void](Wait-Until 10 { -not (Test-Path $script:exe) }); Start-Sleep 2
  $lists[$v] = @(Left)
  Say "$v leaves behind:"; $lists[$v] | ForEach-Object { Say "      $_" }
  # A clean start for the next version.
  Stop-Tether
  foreach ($p in $script:dir, $script:roaming, $script:local) { if (Test-Path $p) { Remove-Item $p -Recurse -Force -ErrorAction SilentlyContinue } }
}
foreach ($v in '0.8.0', '0.8.1') {
  $more = @($lists[$v] | Where-Object { $lists['0.6.0'] -notcontains $_ })
  Check "$v leaves nothing that 0.6.0 does not" ($more.Count -eq 0)
  $more | ForEach-Object { Say "      only ${v}: $_" }
}

# The box on the uninstaller's page (delete the history, settings and phones too) is
# /DELETEAPPDATA when silent. With it, nothing of Tether's may stay.
Start-Process (Join-Path $script:root 'ci\fixtures\Tether_0.8.1_x64-setup.exe') -ArgumentList '/S' -Wait
Start-Process $script:exe -ArgumentList '--autostart'
[void](Wait-Until 15 { (Test-Path $script:log) -and (Select-String -Path $script:log -Pattern 'popup asleep' -Quiet) })
Copy-Text 'left-behind-test'
# Turning Win+V off leaves Tether's key with nothing in it: make that, unless there is one.
if (-not (Test-Path 'HKCU:\Software\app.tether.pc')) { [void](New-Item 'HKCU:\Software\app.tether.pc') }
Start-Process (Join-Path $script:dir 'uninstall.exe') -ArgumentList '/S', '/DELETEAPPDATA' -Wait
[void](Wait-Until 10 { -not (Test-Path $script:exe) }); Start-Sleep 2
$left = @(Left)
Check '0.8.1 with the box ticked leaves nothing' ($left.Count -eq 0)
$left | ForEach-Object { Say "      left: $_" }
Stop-Tether
