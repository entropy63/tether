# Updating the delivered 0.1.0 to the delivered 0.6.0, on a PC in daily use. Run it through
# run.ps1, which refuses a PC that already has Tether and cleans up afterwards.
# Two ways: the new installer run silently over the old app, and clicking through it.

$old = Join-Path $script:root "ci\fixtures\Tether_$($From)_x64-setup.exe"
$new = Join-Path $script:root "ci\fixtures\Tether_$($Version)_x64-setup.exe"

function Entries { @(Get-ItemProperty $script:uninstallKeys -ErrorAction SilentlyContinue | Where-Object DisplayName -like 'Tether*') }
function RunEntry { (Get-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue).Tether }
# Tether processes not started by another Tether (the picture reader is a child).
function Apps {
  $all = @(Get-CimInstance Win32_Process -Filter "Name='tether.exe'")
  @($all | Where-Object { $all.ProcessId -notcontains $_.ParentProcessId })
}
# The installer and whatever it started: nothing else is ever clicked.
function Family($id) {
  $all = @(Get-CimInstance Win32_Process)
  $ids = @($id)
  do { $more = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId); $ids += $more } while ($more.Count)
  $ids
}

# Press the button that carries on, on each page, without ticking anything. Never "Yes".
function Click-Through($process, $label) {
  $end = (Get-Date).AddMinutes(3)
  $page = 0
  while (-not $process.HasExited -and (Get-Date) -lt $end) {
    Start-Sleep 2
    $ids = @(Family $process.Id)
    $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll('Children', [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($w in $windows) {
      if ($ids -notcontains $w.Current.ProcessId) { continue }
      $isButton = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ControlTypeProperty), ([System.Windows.Automation.ControlType]::Button)
      # 'Close' ends the old uninstaller. Only the dialog's own button (id 1), never the title bar's X.
      $b = @($w.FindAll('Descendants', $isButton)) | Where-Object { $_.Current.IsEnabled -and (($_.Current.Name -replace '&') -match '^(Next|Install|Uninstall|OK|Finish)\b' -or (($_.Current.Name -replace '&') -eq 'Close' -and $_.Current.AutomationId -eq '1')) } | Select-Object -First 1
      if ($b) {
        $page++
        Shot "$label-$page" ([IntPtr]$w.Current.NativeWindowHandle)
        Say "      pressed '$($b.Current.Name -replace '&')' in '$($w.Current.Name)'"
        # The last page does not react to Invoke: click Finish with the mouse, only on the installer's own window.
        if (($b.Current.Name -replace '&') -eq 'Finish') {
          $r = $b.Current.BoundingRectangle
          try { Click-At ([int]($r.X + $r.Width / 2)) ([int]($r.Y + $r.Height / 2)) ([IntPtr]$w.Current.NativeWindowHandle) } catch { Say "      (could not click it: $($_.Exception.Message))" }
        }
        else { try { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() } catch { Say "      (could not press it: $($_.Exception.Message))" } }
        break
      }
    }
  }
  if (-not $process.HasExited) { $process.Kill(); return $false }
  return $true
}

function Reset-Install {
  Stop-Tether
  $un = Join-Path $script:dir 'uninstall.exe'
  if (Test-Path $un) { Start-Process $un -ArgumentList '/S' -Wait; [void](Wait-Until 8 { -not (Test-Path $script:exe) }); Start-Sleep 1 }
  foreach ($p in $script:dir, $script:roaming, $script:local) { if (Test-Path $p) { Remove-Item $p -Recurse -Force -ErrorAction SilentlyContinue } }
  Remove-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue
}

function Upgrade($label, [bool]$autostart, [bool]$byHand) {
  Say ""; Say "== $label"
  Reset-Install
  Start-Process $old -ArgumentList '/S' -Wait
  Check "$From is installed" ((Test-Path $script:exe) -and @(Entries).Count -eq 1 -and @(Entries)[0].DisplayVersion -eq $From)

  # Every setting changed, in a file written by 0.1.0's own code.
  $wanted = Get-Content (Join-Path $script:root 'ci\fixtures\settings-0.1.0.json') -Raw | ConvertFrom-Json
  $wanted.start_with_windows = $autostart
  New-Item -ItemType Directory -Force (Split-Path $script:cfg) | Out-Null
  [IO.File]::WriteAllText($script:cfg, ($wanted | ConvertTo-Json -Depth 5))
  Start-Process $script:exe -ArgumentList '--autostart'
  $ready = if ($From -eq '0.1.0') { 'settings: Loaded' } else { 'popup asleep' }
  [void](Wait-Until 15 { (Test-Path $script:log) -and (Select-String -Path $script:log -Pattern $ready -Quiet) }); Start-Sleep 2
  Check "$From runs and reads the changed settings" (@(Apps).Count -eq 1 -and (Get-Content $script:log -Raw) -match 'settings: Loaded')
  Check "$From sets start with Windows as chosen" ([bool](RunEntry) -eq $autostart)
  # From 0.6.0 on there is a history: something copied before the update must still be there.
  if ($From -ne "0.1.0") { Copy-Text "upgrade-first-copy" }
  $before = @(Get-Content $script:log).Count

  # Update with the old app still running.
  if ($byHand) {
    $p = Start-Process $new -PassThru
    Check "the installer can be clicked through" (Click-Through $p $label)
  } else {
    Start-Process $new -ArgumentList '/S' -Wait
  }
  Start-Sleep 5
  Say ("NOTE  Tether processes right after installing: {0}" -f @(Apps).Count)
  if (-not @(Apps).Count) { Start-Process $script:exe -ArgumentList '--autostart' }
  [void](Wait-Until 20 { @(Get-Content $script:log | Select-Object -Skip $before) -match 'popup asleep' }); Start-Sleep 2

  $entries = @(Entries)
  Check "one Tether is installed, and it is $Version" ($entries.Count -eq 1 -and $entries[0].DisplayVersion -eq $Version -and (Get-Item $script:exe).VersionInfo.ProductVersion -like "$Version*")
  $apps = @(Apps)
  Check "one Tether is running, from the install folder" ($apps.Count -eq 1 -and $apps[0].ExecutablePath -eq $script:exe)
  $new06 = @(Get-Content $script:log | Select-Object -Skip $before)
  Check "$Version started and read the settings" (($new06 -match "Tether $([regex]::Escape($Version)) starting") -and ($new06 -match 'settings: Loaded') -and -not (Test-Path "$($script:cfg).bad"))
  $now = Get-Content $script:cfg -Raw | ConvertFrom-Json
  Check "the chosen phone is kept" ($now.audio.phone.id -ceq $wanted.audio.phone.id -and $now.audio.phone.name -ceq $wanted.audio.phone.name)
  Check "auto connect and pause are kept" ($now.audio.auto_connect -eq $wanted.audio.auto_connect -and $now.audio.paused -eq $wanted.audio.paused)
  Check "start with Windows is kept in the settings" ($now.start_with_windows -eq $autostart)
  $entry = RunEntry
  Say "NOTE  start entry: $entry"
  if ($autostart) { Check "the start with Windows entry points at the installed app" ($entry -eq "`"$($script:exe)`" --autostart") }
  else { Check "there is no start with Windows entry" (-not $entry) }

  # A new part: two copies, then the older one fetched back from the history.
  Start-Target
  if ($From -eq '0.1.0') { Copy-Text 'upgrade-first-copy' }
  elseif ($Version -in '0.6.1', '0.6.2', '0.7.0', '0.7.1', '0.8.0', '0.8.1', '0.9.0', '0.9.1', '0.9.2', '0.9.3', '0.9.4', '0.10.0', '0.10.1') { Check 'WebView2Loader.dll is beside the app' (Test-Path (Join-Path $script:dir 'WebView2Loader.dll')) }
  Copy-Text 'second-copy'
  Check "the clipboard popup opens" ((Open-Popup) -ge 0)
  Shot "$label-popup" (PopupWindow)
  Type-Text 'upgrade'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
  Check-Text $(if ($From -eq "0.1.0") { "an earlier copy comes back from the history" } else { "a copy made before the update comes back from the history" }) 'upgrade-first-copy'
  # Diagnosis only: which of the test's own two copies is on the clipboard, and is the popup still up.
  $on = Board-Text
  Say ("NOTE  after Enter: clipboard holds {0}; popup still shown: {1}" -f $(if ($on -ceq 'upgrade-first-copy' -or $on -ceq 'second-copy') { $on } else { 'neither test copy' }), (PopupShown))
  if ((TargetText) -ne 'upgrade-first-copy') { Start-Sleep 5; Say ("NOTE  5 s later the test window holds [{0}]" -f (TargetText)); Shot "$label-after-enter" (TargetWindow) }
  Stop-Target
  Copy-Item $script:log (Join-Path $script:out "$label-tether.log") -Force
}

Upgrade 'silent-autostart-on' $true $false
Upgrade 'silent-autostart-off' $false $false
Upgrade 'by-hand-autostart-on' $true $true
Upgrade 'by-hand-autostart-off' $false $true
Reset-Install
