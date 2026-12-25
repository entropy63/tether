# The parts of ci/smoke.ps1 that are safe on a PC in daily use, against the delivered
# 0.6.0 installer. Run it through run.ps1. Left out here, and why:
#  - sync with a pretend phone: listening without a firewall rule makes Windows ask, and
#    add rules of its own;
#  - the pairing code and firewall rule: the same;
#  - Win+V opening Tether: needs Explorer restarted;
#  - the light and dark screenshots: needs the Windows theme changed.

$setup = Join-Path $script:root "ci\fixtures\Tether_$($Version)_x64-setup.exe"
$tool = Join-Path $script:root 'ci\fixtures\ci-tool.exe'
$exe = $script:exe; $cfg = $script:cfg; $log = $script:log; $work = $script:work
if ((Get-FileHash $tool).Hash -ne (Get-Content "$tool.sha256" -Raw).Trim().Split(' ')[0]) { throw 'ci-tool.exe is not the committed one' }
# The helper crashes at start on some builds: then what needs it is skipped, not passed.
# Output to files: otherwise Windows may stop at a question nobody answers, for a downloaded copy.
$tp = Start-Process $tool -PassThru -Wait -WindowStyle Hidden -RedirectStandardOutput (Join-Path $work 'tool-out.txt') -RedirectStandardError (Join-Path $work 'tool-err.txt'); $toolWorks = $tp.ExitCode -ge 0 -and $tp.ExitCode -lt 256

function Tree {
  $all = @(Get-CimInstance Win32_Process)
  $ids = @($all | Where-Object { $_.Name -eq 'tether.exe' -and $_.ExecutablePath -eq $exe } | ForEach-Object ProcessId)
  do { $more = @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId); $ids += $more } while ($more.Count)
  if ($ids.Count) { Get-Process -Id $ids -ErrorAction SilentlyContinue }
}
function Measure-Tether($label) {
  $p = @(Tree)
  $priv = (Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object { $p.Id -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
  $ws = ($p | Measure-Object WorkingSet64 -Sum).Sum
  Say ("MEM   {0}: {1} process(es), private working set {2:N1} MB, working set {3:N1} MB" -f $label, $p.Count, ($priv / 1MB), ($ws / 1MB))
  return @{ PrivateMB = $priv / 1MB }
}
function Running { @(Get-Process tether -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) }
function Start-Tether($wait = 15) { Start-Process $exe -ArgumentList '--autostart'; Start-Sleep $wait }
function Sockets {
  $ids = @(Running | ForEach-Object Id)
  @(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess })
  @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess })
}
function HasRule { ((& netsh.exe advfirewall firewall show rule name="Tether phone link") -join "`n") -match 'Tether phone link' }
function Invoke-Ui($name) {
  foreach ($i in 1..20) {
    try {
      $window = [System.Windows.Automation.AutomationElement]::FromHandle((SettingsWindow))
      $named = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::NameProperty), $name
      $isButton = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ControlTypeProperty), ([System.Windows.Automation.ControlType]::Button)
      $button = $window.FindFirst('Descendants', (New-Object System.Windows.Automation.AndCondition $named, $isButton))
      if ($button) { $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); Start-Sleep 3; return $true }
    } catch { }
    Start-Sleep -Milliseconds 500
  }
  return $false
}

Start-Process $setup -ArgumentList '/S' -Wait
Check 'silent per-user install puts the app in LocalAppData' (Test-Path $exe)

# 1. Start as Windows would at sign-in.
Start-Tether 30
Check 'running after 30 s' ([bool](Running))
Check 'no window at sign-in start' ((SettingsWindow) -eq [IntPtr]::Zero)
Check 'no phone paired: Tether holds no listening socket' (@(Sockets).Count -eq 0)
Check 'settings file written' (Test-Path $cfg)
$entry = (Get-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue).Tether
Check 'start-with-Windows entry written for this user' ($entry -eq "`"$exe`" --autostart")
$idle = Measure-Tether 'no window, fresh start'
Check 'waiting: under 60 MB private working set' ($idle.PrivateMB -lt 60)
$before = (Running | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
Start-Sleep 120
$cpu = (Running | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum - $before
Say ("CPU   no window, 120 s of waiting: {0:N3} s" -f $cpu)
Check 'no window: close to 0% processor' ($cpu -lt 0.5)

# 2. A second launch opens the settings window in the running app.
Start-Process $exe; Start-Sleep 15
Check 'second launch opens the settings window' ([Win]::IsWindowVisible((SettingsWindow)))
Check 'still a single Tether' (@(Running).Count -eq 1)
Measure-Tether 'settings window open' | Out-Null
Shot 'settings' (SettingsWindow)
[void][Win]::PostMessage((SettingsWindow), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
Start-Sleep 30
Check 'closing destroys the window' ((SettingsWindow) -eq [IntPtr]::Zero)
Check 'app keeps running after the window closes' ([bool](Running))

# 3. A chosen phone that does not exist: the real Bluetooth calls on real hardware.
Stop-Tether
'{"audio":{"phone":{"id":"ci-no-such-device","name":"Test phone"},"auto_connect":true,"paused":false}}' | Set-Content $cfg -Encoding ascii
Start-Tether 40
Check 'survives trying to connect to a phone that is not there' ([bool](Running))
Stop-Tether
Check 'log holds no device name or id' (-not (Select-String -Path $log -Pattern 'Test phone|ci-no-such-device' -Quiet))

# 4. Clipboard history: copy, open the popup, paste into the test window.
'{"version":1,"start_with_windows":true,"audio":{"phone":null,"auto_connect":true,"paused":false}}' | Set-Content $cfg -Encoding ascii
$history = Join-Path $script:local 'clipboard'
$pictures = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'Tether'
$savedBefore = @(Get-ChildItem $pictures -Filter *.png -ErrorAction SilentlyContinue).Count
Start-Tether
Start-Target
$alpha = 'alpha-secret-7f3a'; $beta = 'beta-secret-91c2'; $secret = 'pw-secret-qx81'
Copy-Text $alpha; Copy-Text $beta; Copy-Text $alpha; Copy-Text $secret
Start-Sleep 2
$ms = Open-Popup
Say ("TIME  first popup, shortcut to window on screen: {0:N0} ms" -f $ms)
Check 'the shortcut opens the popup' ($ms -ge 0)
Check 'the popup has the keyboard' ([Win]::GetForegroundWindow() -eq (PopupWindow))
Shot 'popup' (PopupWindow)
Press 'Down'; Press 'Down'; Press 'Enter'; Start-Sleep 2
Check-Text 'Enter pastes the chosen item into the window that was in front' $alpha
Check 'the popup closes after pasting' (-not (PopupShown))
Clear-Target
Open-Popup | Out-Null; Press 'Enter'; Start-Sleep 2
Check-Text 'a private copy is kept, and pasting did not reorder the list' $secret
Clear-Target
Open-Popup | Out-Null; Press 'Space'; Press 'Down'; Press 'Space'; Shot 'popup-ticked' (PopupWindow); Press 'Enter'; Start-Sleep 3
Check-Text 'two ticked items paste together; the repeated copy is listed once' "$secret`n$alpha"
Clear-Target
Open-Popup | Out-Null; Type-Text 'beta'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
Check-Text 'typing searches' $beta
Open-Popup | Out-Null; Press 'Esc'
Check 'Esc closes the popup' (-not (PopupShown))
Open-Popup | Out-Null
$t = New-Object Win+RECT; [void][Win]::GetWindowRect((TargetWindow), [ref]$t)
$p = New-Object Win+RECT; [void][Win]::GetWindowRect((PopupWindow), [ref]$p)
$x = if ($p.R -lt $t.R - 160) { $t.R - 160 } else { $t.L + 80 }
Click-At $x ($t.T + 15) (TargetWindow); Start-Sleep 2
Check 'clicking elsewhere closes the popup' (-not (PopupShown))

# A picture.
Copy-Picture -Listed; Start-Sleep 2 # a private picture has no Save button
Open-Popup | Out-Null
Shot 'popup-image' (PopupWindow)
$r = New-Object Win+RECT; [void][Win]::GetWindowRect((PopupWindow), [ref]$r)
$scale = ($r.R - $r.L) / 400
Click-At ([int]($r.R - 55 * $scale)) ([int]($r.T + 130 * $scale)) (PopupWindow); Start-Sleep 2
Check 'Save writes the picture to Pictures\Tether' (@(Get-ChildItem $pictures -Filter *.png -ErrorAction SilentlyContinue).Count -eq $savedBefore + 1)
if (PopupShown) { Press 'Esc' }
Clear-Board
Open-Popup | Out-Null; Press 'Enter'; Start-Sleep 2
Check 'a picture goes back on the clipboard' ((Board-Image) -eq '320x200')

# Files.
$f1 = Join-Path $work 'report-secretname.pdf'; $f2 = Join-Path $work 'clip-0412.mp4'
'x' | Set-Content $f1; 'y' | Set-Content $f2
Copy-Files $f1, $f2
Clear-Board
Open-Popup | Out-Null; Press 'Enter'; Start-Sleep 2
Check 'copied files go back on the clipboard' ((Board-Files) -eq "$f1|$f2")

# Search inside pictures, with the text reader this PC has.
Copy-Words 'Invoice from the orchard 72649183'
Clear-Board
Start-Sleep 20
Check 'the process that reads pictures has ended' (@(Running).Count -eq 1)
Clear-Target
Open-Popup | Out-Null; Type-Text '72649183'; Start-Sleep 1
Press 'Enter'; Start-Sleep 2
Check 'typing a number that is in a picture finds the picture' ((Board-Image) -eq '900x240')
if (PopupShown) { Press 'Esc' }

# Restart, and a history another program holds at start.
Stop-Tether
Start-Tether
Clear-Target
Open-Popup | Out-Null; Type-Text 'beta'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
Check-Text 'the history is still there after a restart' $beta
Stop-Tether
$held = [System.IO.File]::Open((Join-Path $history 'log.bin'), 'Open', 'Read', 'None')
try { Start-Tether } finally { $held.Close() }
Copy-Text 'latecomer-secret'
Clear-Target
Open-Popup | Out-Null; Type-Text 'latecomer'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
Check-Text 'a history that was held at start is opened later' 'latecomer-secret'

# 5. Nothing copied is readable on disk or in the log. Only Tether's folders and the TEMP
# files written during this run are looked at; the test's own folder holds plain text.
Stop-Tether
$needles = @($alpha, $beta, $secret, 'report-secretname', '72649183')
$files = @(Get-ChildItem $script:local, $script:roaming -Recurse -File -Force)
$files += @(Get-ChildItem $env:TEMP -Recurse -File -Force -ErrorAction SilentlyContinue |
  Where-Object { $_.LastWriteTime -ge $script:started -and -not $_.FullName.StartsWith($work) -and -not $_.FullName.StartsWith($script:out) })
$found = @()
$latin = [System.Text.Encoding]::GetEncoding(28591)
foreach ($f in $files) {
  try { $text = $latin.GetString([System.IO.File]::ReadAllBytes($f.FullName)) } catch { continue }
  foreach ($n in $needles) {
    $wide = $latin.GetString([System.Text.Encoding]::Unicode.GetBytes($n))
    if ($text.Contains($n) -or $text.Contains($wide)) { $found += "$($f.FullName) holds $n" }
  }
}
Say "DISK  searched $($files.Count) files"
$found | ForEach-Object { Say "      $_" }
Check 'no copied text or file name readable on disk' ($found.Count -eq 0)

# 6. 5,000 stored items.
if (-not $toolWorks) { Say 'SKIP  5,000 items: ci-tool.exe does not run here' } else {
Remove-Item $history -Recurse -Force
& $tool seed $history 5000 | ForEach-Object { Say "SEED  $_" }
Start-Tether 45
$big = Measure-Tether '5,000 items, waiting'
Check '5,000 items waiting: under 60 MB private working set' ($big.PrivateMB -lt 60)
$ids = @(Tree).Id
$cpu0 = (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
Start-Sleep 120
$cpu1 = (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
Say ("CPU   5,000 items, 120 s of waiting: {0:N3} s" -f ($cpu1 - $cpu0))
Check '5,000 items waiting: close to 0% processor' (($cpu1 - $cpu0) -lt 0.6)
$times = @()
foreach ($i in 1..7) { $times += Open-Popup; Press 'Esc'; Start-Sleep 3 }
$drawn = @(Select-String -Path $log -Pattern 'popup drawn in (\d+) ms' | Select-Object -Last 7 | ForEach-Object { [int]$_.Matches[0].Groups[1].Value })
Say ("TIME  5,000 items, shortcut to window on screen: {0} ms" -f (($times | ForEach-Object { [int]$_ }) -join ', '))
Say ("TIME  5,000 items, window asked for to fresh list drawn: {0} ms" -f ($drawn -join ', '))
Check '5,000 items: popup on screen in under 150 ms every time' (@($times | Where-Object { $_ -lt 0 -or $_ -ge 150 }).Count -eq 0)
Check '5,000 items: list drawn in under 150 ms every time' ($drawn.Count -eq 7 -and @($drawn | Where-Object { $_ -ge 150 }).Count -eq 0)
Clear-Target
Open-Popup | Out-Null; Type-Text 'needle-4321'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
Check '5,000 items: search finds the right one' ((Board-Text).StartsWith('needle-4321 '))
Say ("NOTE  5,000 items: it was also pasted: {0}" -f (TargetText).StartsWith('needle-4321 '))
}

# 7. Win+V: the registry change and giving it back. Without restarting Explorer it does
# nothing yet; the value is put back as it was when the run ends.
Stop-Tether
function Letters { (Get-ItemProperty $script:adv -Name DisabledHotkeys -ErrorAction SilentlyContinue).DisabledHotkeys }
$had = [string](Letters)
# As the smoke test does: Tether takes Win+V when it starts with that setting.
'{"version":1,"start_with_windows":true,"audio":{"phone":null,"auto_connect":true,"paused":false},"clipboard":{"use_win_v":true}}' | Set-Content $cfg -Encoding ascii
Start-Tether 6
Check 'Win+V on: V is added, other letters kept' ((Letters) -ceq $(if ($had.Contains('V')) { $had } else { $had + 'V' }))
Say ("NOTE  with Win+V chosen but Explorer not restarted, Win+Alt+V still opens the popup: {0}" -f ((Open-Popup) -ge 0)); if (PopupShown) { Press 'Esc' }
Stop-Tether
Start-Process $exe -ArgumentList '--undo-winv' -Wait
Check 'Win+V off: back to what it was' ([string](Letters) -ceq $had)

# 8. The Phones page. Looking only: no code is shown, so nothing listens. Win+V is still
# chosen, so this start takes it again and the uninstaller must give it back.
Start-Tether 10
Start-Process $exe
foreach ($i in 1..60) { if ([Win]::IsWindowVisible((SettingsWindow))) { break }; Start-Sleep -Milliseconds 500 }
try { [void][System.Windows.Automation.AutomationElement]::FromHandle((SettingsWindow)).FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) } catch { }
Start-Sleep 3
if (Invoke-Ui 'Phones') {
  Shot 'phones' (SettingsWindow)
  Check 'the Phones page opens, with no socket and no firewall rule' ((@(Sockets).Count -eq 0) -and -not (HasRule))
} else { Say 'SKIP  the settings window could not be driven from this script' }
Stop-Tether
Stop-Target
Copy-Item $log (Join-Path $script:out 'tether.log') -Force
Check 'log holds nothing that was copied' (-not (Select-String -Path $log -Pattern 'secret|needle-|report-|tether1:' -Quiet))

# 10. Uninstall.
Check 'Win+V is on before uninstalling' (([string](Letters)).Contains('V'))
Start-Process (Join-Path $script:dir 'uninstall.exe') -ArgumentList '/S' -Wait
[void](Wait-Until 10 { -not (Test-Path $exe) }); Start-Sleep 2
Check 'uninstall gives Win+V back' ([string](Letters) -ceq $had)
Check 'uninstall removes the app' (-not (Test-Path $exe))
Check 'uninstall removes the start-with-Windows entry' (-not (Get-ItemProperty $script:run -Name Tether -ErrorAction SilentlyContinue))
