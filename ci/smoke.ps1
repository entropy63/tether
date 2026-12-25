# Installs the freshly built app on the CI Windows machine, runs it and records what
# can be checked without Bluetooth hardware: it starts, the settings window opens
# and is destroyed, the clipboard history copies, pastes into a real window and keeps
# nothing readable on disk, speed, memory and processor use, Win+V, sync with a
# pretend phone, clean uninstall.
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
  if ($h -eq [IntPtr]::Zero) { Say "NOTE  no window to photograph for $name"; return }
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

# ---- the phone link: sockets, the firewall rule and the settings page ---------
# Every socket Tether itself holds open (the web view's own processes are not counted).
function Sockets {
  $ids = @(Get-Process tether -ErrorAction SilentlyContinue | ForEach-Object Id)
  @(Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess })
  @(Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess })
}
function RuleText { (& netsh.exe advfirewall firewall show rule name="Tether phone link" verbose) -join "`n" }
function HasRule { (RuleText) -match 'Tether phone link' }
# Presses a button of the settings window by its name, the way a screen reader would.
function Invoke-Ui($name) {
  foreach ($i in 1..20) {
    try {
      Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
      $window = [System.Windows.Automation.AutomationElement]::FromHandle((SettingsWindow))
      $named = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::NameProperty), $name
      $isButton = New-Object System.Windows.Automation.PropertyCondition ([System.Windows.Automation.AutomationElement]::ControlTypeProperty), ([System.Windows.Automation.ControlType]::Button)
      $both = New-Object System.Windows.Automation.AndCondition $named, $isButton
      $button = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $both)
      if ($button) {
        $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        Start-Sleep 3
        return $true
      }
    } catch { }
    Start-Sleep -Milliseconds 500
  }
  return $false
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
Check 'no phone paired: Tether holds no listening socket' (@(Sockets).Count -eq 0)
Check 'settings file written' (Test-Path $cfg)
$entry = (Get-ItemProperty $run -Name Tether -ErrorAction SilentlyContinue).Tether
Check 'start-with-Windows entry written for this user' ($entry -eq "`"$exe`" --autostart")
Check 'no machine-wide start entry' (-not (Get-ItemProperty ($run -replace '^HKCU', 'HKLM') -Name Tether -ErrorAction SilentlyContinue))
$idle = Measure-Tether 'no window, fresh start'
Check 'waiting (popup prepared, asleep): under 60 MB private working set' ($idle.PrivateMB -lt 60)
Check 'the prepared popup was put to sleep' ([bool](Select-String -Path $log -Pattern 'popup asleep: true' -Quiet))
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
Check 'closed again: under 60 MB private working set' ($after.PrivateMB -lt 60)

# 3. A chosen phone that does not exist: exercises the real Windows Bluetooth calls.
Stop-Tether
'{"audio":{"phone":{"id":"ci-no-such-device","name":"Test phone"},"auto_connect":true,"paused":false}}' | Set-Content $cfg -Encoding ascii
Theme $true
Start-Process $exe -ArgumentList '--autostart'
Start-Sleep 40
Check 'survives trying to connect to a phone that is not there' ([bool](Get-Process tether -ErrorAction SilentlyContinue))
Measure-Tether 'no window, retrying a missing phone' | Out-Null
Start-Process $exe
Start-Sleep 15
Shot 'settings-light-missing-phone'

Stop-Tether
Check 'log written' (Test-Path $log)
Copy-Item $log (Join-Path $Out 'tether.log')
Check 'log holds no device name or id' (-not (Select-String -Path $log -Pattern 'Test phone|ci-no-such-device' -Quiet))

# 4. Clipboard history: copy, open the popup, paste into a real window.
Stop-Tether
'{"version":1,"start_with_windows":true,"audio":{"phone":null,"auto_connect":true,"paused":false}}' | Set-Content $cfg -Encoding ascii
$history = Join-Path $env:LOCALAPPDATA 'app.tether.pc\clipboard'
$pictures = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'Tether'
Theme $false
Start-Process $exe -ArgumentList '--autostart'
Start-Sleep 15
Start-Target
$alpha = 'alpha-secret-7f3a'; $beta = 'beta-secret-91c2'; $secret = 'pw-secret-qx81'
Copy-Item-Text 'set-text' $alpha
Copy-Item-Text 'set-text' $beta
Copy-Item-Text 'set-text' $alpha
Copy-Item-Text 'set-private' $secret
Start-Sleep 2

$ms = Open-Popup
Say ("TIME  first popup, shortcut to window on screen: {0:N0} ms" -f $ms)
Check 'the shortcut opens the popup' ($ms -ge 0)
Check 'the popup has the keyboard' ([Win]::GetForegroundWindow() -eq (PopupWindow))
Shot 'popup-dark' (PopupWindow)
Press 'Down'; Press 'Down'; Press 'Enter'; Start-Sleep 2
Check-Text 'Enter pastes the chosen item into the window that was in front' $alpha
Check 'the popup closes after pasting' (-not (PopupShown))

Clear-Target
Open-Popup | Out-Null; Press 'Enter'; Start-Sleep 2
Check-Text 'a password marked private is kept, and pasting did not reorder the list' $secret

Clear-Target
Open-Popup | Out-Null
Press 'Space'; Press 'Down'; Press 'Space'
Shot 'popup-ticked' (PopupWindow)
Press 'Enter'; Start-Sleep 3
Check-Text 'two ticked items paste together; the repeated copy moved up and is listed once' "$secret`n$alpha"

Clear-Target
Open-Popup | Out-Null; Type-Text 'beta'; Start-Sleep 1
Shot 'popup-search' (PopupWindow)
Press 'Enter'; Start-Sleep 2
Check-Text 'typing searches' $beta

Open-Popup | Out-Null; Press 'Esc'
Check 'Esc closes the popup' (-not (PopupShown))
Open-Popup | Out-Null
$t = New-Object Win+RECT; [void][Win]::GetWindowRect((TargetWindow), [ref]$t)
$p = New-Object Win+RECT; [void][Win]::GetWindowRect((PopupWindow), [ref]$p)
$x = if ($p.R -lt $t.R - 160) { $t.R - 160 } else { $t.L + 80 }
[void][Win]::SetCursorPos($x, $t.T + 15); Start-Sleep -Milliseconds 300
[Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 2
Say ("NOTE  after the click the target is in front: {0}" -f ([Win]::GetForegroundWindow() -eq (TargetWindow)))
Check 'clicking elsewhere closes the popup' (-not (PopupShown))

# A picture.
Copy-Item-Text 'set-image' ''
Start-Sleep 2
Open-Popup | Out-Null
Shot 'popup-image' (PopupWindow)
$r = New-Object Win+RECT; [void][Win]::GetWindowRect((PopupWindow), [ref]$r)
$scale = ($r.R - $r.L) / 400
[void][Win]::SetCursorPos([int]($r.R - 55 * $scale), [int]($r.T + 130 * $scale)); Start-Sleep -Milliseconds 500
[Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep 2
Shot 'popup-image-saved' (PopupWindow)
Check 'Save writes the picture to Pictures\Tether' (@(Get-ChildItem $pictures -Filter *.png -ErrorAction SilentlyContinue).Count -eq 1)
if (PopupShown) { Press 'Esc' }
Copy-Item-Text 'clear' ''
Open-Popup | Out-Null; Press 'Enter'; Start-Sleep 2
Check 'a picture goes back on the clipboard' ((Clip 'get-image') -eq '320x200')

# Files.
$f1 = Join-Path $env:RUNNER_TEMP 'report-secretname.pdf'; $f2 = Join-Path $env:RUNNER_TEMP 'clip-0412.mp4'
'x' | Set-Content $f1; 'y' | Set-Content $f2
Copy-Item-Text 'set-files' "$f1|$f2"
Copy-Item-Text 'clear' ''
Open-Popup | Out-Null
Shot 'popup-files' (PopupWindow)
Press 'Enter'; Start-Sleep 2
Check 'copied files go back on the clipboard' ((Clip 'get-files') -eq "$f1|$f2")

# Search inside pictures. The words are only in the picture, never typed or copied as text.
# The number is what the disk check below looks for: a plain word can be in the web view's
# own block lists.
Copy-Item-Text 'set-words' 'Invoice from the orchard 72649183'
Copy-Item-Text 'clear' ''
Start-Sleep 20
Check 'the process that reads pictures has ended' (@(Get-Process tether -ErrorAction SilentlyContinue).Count -eq 1)
Clear-Target
# Searching for the number shows that it was read, so the disk check below means something.
Open-Popup | Out-Null; Type-Text '72649183'; Start-Sleep 1
Shot 'popup-search-picture' (PopupWindow)
Press 'Enter'; Start-Sleep 2
Check 'typing a number that is in a picture finds the picture' ((Clip 'get-image') -eq '900x240')
if (PopupShown) { Press 'Esc' }
Measure-Tether 'after reading pictures' | Out-Null

# Restart: the history is read back with the key Windows keeps.
Stop-Tether
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 15
Clear-Target
Open-Popup | Out-Null; Type-Text 'beta'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
Check-Text 'the history is still there after a restart' $beta

# Another program holds the history when Tether starts (a virus scanner, a backup):
# it is opened again when it is wanted, without a restart.
Stop-Tether
$held = [System.IO.File]::Open((Join-Path $history 'log.bin'), 'Open', 'Read', 'None')
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 15
$held.Close()
Copy-Item-Text 'set-text' 'latecomer-secret'
Clear-Target
Open-Popup | Out-Null; Type-Text 'latecomer'; Start-Sleep 1; Press 'Enter'; Start-Sleep 2
Check-Text 'a history that was held at start is opened later' 'latecomer-secret'

Theme $true
Stop-Tether
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 15
Open-Popup | Out-Null
Shot 'popup-light' (PopupWindow)
Press 'Esc'
Theme $false

# 5. Nothing copied is readable on disk or in the log.
Stop-Tether
Stop-Process -Id $target.Id -Force
Remove-Item $targetFile -ErrorAction SilentlyContinue
$needles = @($alpha, $beta, $secret, 'report-secretname', '72649183')
$files = @(Get-ChildItem (Join-Path $env:LOCALAPPDATA 'app.tether.pc'), (Join-Path $env:APPDATA 'app.tether.pc') -Recurse -File -Force)
$files += @(Get-ChildItem $env:TEMP -Recurse -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -notin 'report-secretname.pdf', 'clip-0412.mp4' })
$found = @()
$latin = [System.Text.Encoding]::GetEncoding(28591)
foreach ($f in $files) {
  try { $text = $latin.GetString([System.IO.File]::ReadAllBytes($f.FullName)) } catch { continue }
  foreach ($n in $needles) {
    $wide = $latin.GetString([System.Text.Encoding]::Unicode.GetBytes($n))
    if ($text.Contains($n) -or $text.Contains($wide)) { $found += "$($f.FullName) holds $n" }
  }
}
Say "DISK  searched $($files.Count) files in the app folders and TEMP"
$found | ForEach-Object { Say "      $_" }
Check 'no copied text or file name readable on disk' ($found.Count -eq 0)
Check 'history files exist' ([bool](Get-ChildItem $history -File -ErrorAction SilentlyContinue))

# 6. 5,000 stored items.
Remove-Item $history -Recurse -Force
& target\release\examples\ci-tool.exe seed $history 5000 | ForEach-Object { Say "SEED  $_" }
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 45
$big = Measure-Tether '5,000 items, waiting'
Check '5,000 items waiting: under 60 MB private working set' ($big.PrivateMB -lt 60)
$ids = @(Tree).Id
$cpu0 = (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
Start-Sleep 120
$cpu1 = (Get-Process -Id $ids -ErrorAction SilentlyContinue | ForEach-Object { $_.TotalProcessorTime.TotalSeconds } | Measure-Object -Sum).Sum
Say ("CPU   5,000 items, 120 s of waiting, all Tether processes: {0:N3} s ({1:N3}% of one core)" -f ($cpu1 - $cpu0), (($cpu1 - $cpu0) / 120 * 100))
Check '5,000 items waiting: close to 0% processor' (($cpu1 - $cpu0) -lt 0.6)
Start-Target
$times = @()
foreach ($i in 1..7) { $times += Open-Popup; Press 'Esc'; Start-Sleep 3 }
$drawn = @(Select-String -Path $log -Pattern 'popup drawn in (\d+) ms' | Select-Object -Last 7 | ForEach-Object { [int]$_.Matches[0].Groups[1].Value })
Say ("TIME  5,000 items, shortcut to window on screen: {0} ms" -f (($times | ForEach-Object { [int]$_ }) -join ', '))
Say ("TIME  5,000 items, window asked for to fresh list drawn: {0} ms" -f ($drawn -join ', '))
Check '5,000 items: popup on screen in under 150 ms every time' (($times | Where-Object { $_ -lt 0 -or $_ -ge 150 }).Count -eq 0)
Check '5,000 items: list drawn in under 150 ms every time' ($drawn.Count -eq 7 -and ($drawn | Where-Object { $_ -ge 150 }).Count -eq 0)
Clear-Target
Open-Popup | Out-Null
Shot 'popup-5000' (PopupWindow)
Type-Text 'needle'; Chord @([byte]0xBD); Type-Text '4321'; Start-Sleep 1
Press 'Enter'; Start-Sleep 2
Copy-Item $log (Join-Path $Out 'tether.log') -Force
Check '5,000 items: search finds one and pastes it' ((TargetText).StartsWith('needle-4321 '))
Measure-Tether '5,000 items, after use' | Out-Null

# 7. Win+V: the opt-in change to Windows, and giving it back.
Stop-Tether
$adv = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
function Letters { (Get-ItemProperty $adv -Name DisabledHotkeys -ErrorAction SilentlyContinue).DisabledHotkeys }
Remove-ItemProperty $adv -Name DisabledHotkeys -ErrorAction SilentlyContinue
& target\release\examples\ci-tool.exe winv-on
Check 'Win+V on: V is added where there was no value' ((Letters) -ceq 'V')
Start-Process $exe -ArgumentList '--undo-winv' -Wait
Check 'Win+V off: a value Tether made is deleted' ($null -eq (Letters))
Set-ItemProperty $adv -Name DisabledHotkeys -Value 'E' -Type ExpandString
& target\release\examples\ci-tool.exe winv-on
Check 'Win+V on: other letters are kept' ((Letters) -ceq 'EV')
# Updating by hand runs the old uninstaller, which gives Win+V back: the app takes it again.
Start-Process $exe -ArgumentList '--undo-winv' -Wait
$json = Get-Content $cfg -Raw | ConvertFrom-Json
$json | Add-Member -NotePropertyName clipboard -NotePropertyValue @{ use_win_v = $true } -Force
$json | ConvertTo-Json -Depth 5 | Set-Content $cfg -Encoding ascii
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 10
Check 'with Win+V chosen, starting the app takes it again' ((Letters) -ceq 'EV')
Stop-Tether
if (Get-Process explorer -ErrorAction SilentlyContinue) {
  & target\release\examples\ci-tool.exe restart-explorer
  Check 'Explorer restarts and the taskbar comes back' (($LASTEXITCODE -eq 0) -and [bool](Get-Process explorer -ErrorAction SilentlyContinue))
  Start-Sleep 8
  $json = Get-Content $cfg -Raw | ConvertFrom-Json
  $json | Add-Member -NotePropertyName clipboard -NotePropertyValue @{ use_win_v = $true } -Force
  $json | ConvertTo-Json -Depth 5 | Set-Content $cfg -Encoding ascii
  Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 15
  $ms = Open-Popup @([byte]$VK.Win, [byte]$VK.V)
  Check 'after the restart, Win+V opens Tether' ($ms -ge 0)
  Shot 'popup-win-v' (PopupWindow)
  if (PopupShown) { Press 'Esc' }
  Stop-Tether
} else {
  Say 'SKIP  no Explorer on this build machine: Win+V after a restart is not tested here'
}
Stop-Process -Id $target.Id -Force
Remove-Item $targetFile -ErrorAction SilentlyContinue
Copy-Item $log (Join-Path $Out 'tether.log') -Force
Check 'log holds nothing that was copied' (-not (Select-String -Path $log -Pattern 'secret|needle-|report-' -Quiet))

# 8. The Phones page. Nothing is paired here; no power command is ever sent.
Stop-Tether
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 10
Start-Process $exe
# The window shows itself once its page takes clicks: wait for that, not for a time.
foreach ($i in 1..60) { if ([Win]::IsWindowVisible((SettingsWindow))) { break }; Start-Sleep -Milliseconds 500 }
Check 'the settings window is shown before it is clicked' ([Win]::IsWindowVisible((SettingsWindow)))
# The web view builds its accessibility tree when it is first asked, and a click sent
# into the half-built tree is lost. So ask once without clicking.
try {
  Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
  $page = [System.Windows.Automation.AutomationElement]::FromHandle((SettingsWindow))
  [void]$page.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
} catch { }
Start-Sleep 3
if (Invoke-Ui 'Phones') {
  foreach ($i in 1..2) {
    if (Select-String -Path $log -Pattern 'phones: page shown' -Quiet) { break }
    Say 'NOTE  the Phones page did not open on the click: clicking again'
    [void](Invoke-Ui 'Phones')
  }
  Shot 'phones-dark'
  Check 'the Phones page opens' ([bool](Select-String -Path $log -Pattern 'phones: page shown' -Quiet))
  Check 'looking at the Phones page opens no socket' (@(Sockets).Count -eq 0)
  Check 'no firewall rule is added by itself' (-not (HasRule))
  if (Invoke-Ui 'Show the code') {
    Shot 'phones-explain'
    Check 'the rule is explained first: still no rule and no socket' ((-not (HasRule)) -and (@(Sockets).Count -eq 0))
    # This machine's user already has administrator rights, so Windows does not ask.
    if (Invoke-Ui 'Allow and show the code') {
      Start-Sleep 5
      $rule = RuleText
      Say $rule
      Check 'the rule is for this program, private networks, the same network, TCP and UDP' (
        $rule.ToLower().Contains($exe.ToLower()) -and ($rule -match 'Profiles:\s+Private\s') -and
        ($rule -match 'RemoteIP:\s+LocalSubnet') -and ($rule -match 'Protocol:\s+TCP') -and ($rule -match 'Protocol:\s+UDP'))
      Check 'while the code shows, the PC listens' (@(Sockets).Count -ge 1)
      Shot 'phones-code'
      Check 'leaving the Phones page ends pairing and closes the socket' ((Invoke-Ui 'General') -and (@(Sockets).Count -eq 0))
      Check 'a new code can be shown after coming back' ((Invoke-Ui 'Phones') -and (Invoke-Ui 'Show the code') -and (@(Sockets).Count -ge 1))
      [void][Win]::PostMessage((SettingsWindow), 0x0112, [IntPtr]0xF020, [IntPtr]::Zero) # minimize
      Start-Sleep 5
      Check 'minimizing the window ends pairing and closes the socket' (@(Sockets).Count -eq 0)
      [void][Win]::PostMessage((SettingsWindow), 0x0112, [IntPtr]0xF120, [IntPtr]::Zero) # restore
      Start-Sleep 3
      Check 'the code can be shown once more' ((Invoke-Ui 'Show the code') -and (@(Sockets).Count -ge 1))
      [void][Win]::PostMessage((SettingsWindow), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
      Start-Sleep 8
      Check 'closing the window closes pairing and the socket' (@(Sockets).Count -eq 0)
      Start-Process $exe; Start-Sleep 10
      Check 'with no phone paired, the button removes the rule' (
        (Invoke-Ui 'Phones') -and (Invoke-Ui 'Remove the firewall rule') -and (-not (HasRule)))
    } else { Check 'the Allow button can be pressed' $false }
  } else { Check 'the Show the code button can be pressed' $false }
} else {
  Say 'SKIP  the settings window could not be driven from this script: Phones page not tested here'
}
Stop-Tether
Copy-Item $log (Join-Path $Out 'tether.log') -Force
Check 'log holds no pairing code' (-not (Select-String -Path $log -Pattern 'tether1:' -Quiet))

# 9. Clipboard sync through the installed app, with a pretend phone on this machine
# (ci-tool): the pairing files are written as pairing would write them.
$ci = 'target\release\examples\ci-tool.exe'
$phoneDir = Join-Path $env:RUNNER_TEMP 'tether-phone'
$roaming = Join-Path $env:APPDATA 'app.tether.pc'
$local = Join-Path $env:LOCALAPPDATA 'app.tether.pc'
# (Not "$out": PowerShell ignores case, and $Out is this script's results folder.)
function Phone { $said = & $ci phone $phoneDir @args 2>&1 | ForEach-Object { "$_" }; $script:phoneExit = $LASTEXITCODE; @($said) }
function Same-File($a, $b) { (Test-Path $b) -and ((Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash) }
Remove-Item $history, $phoneDir -Recurse -Force -ErrorAction SilentlyContinue
& $ci pair-phone $roaming $local $phoneDir
Check 'sync: a test phone is paired' ($LASTEXITCODE -eq 0)
# Section 7 left Tether on Win+V. Back to Win+Alt+V here; put back below, because the
# uninstall check looks at Win+V.
$savedSettings = Get-Content $cfg -Raw
$json = $savedSettings | ConvertFrom-Json
$json | Add-Member -NotePropertyName clipboard -NotePropertyValue @{ use_win_v = $false } -Force
$json | ConvertTo-Json -Depth 5 | Set-Content $cfg -Encoding ascii
& netsh.exe advfirewall firewall add rule name="Tether phone link" dir=in action=allow program="$exe" profile=private | Out-Null
Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 12
Check 'sync: with a paired phone the PC listens' (@(Sockets).Count -ge 1)
Start-Target

$said = Phone copy 'sync-from-phone-123'
if ($script:phoneExit) { Say ($said -join "`n") }
Check 'sync: the phone connects and sends a copy' ($script:phoneExit -eq 0)
Start-Sleep 3
Check 'sync: the phone copy is the PC clipboard' (((Clip 'get-text') -join '') -ceq 'sync-from-phone-123')
Clear-Target
Check 'sync: the popup opens' ((Open-Popup) -ge 0)
Shot 'popup-sync-phone' (PopupWindow)
Press 'Enter'; Start-Sleep 2
Check-Text 'sync: the phone copy pastes on the PC' 'sync-from-phone-123'

Copy-Item-Text 'set-text' 'sync-from-pc-456'
$said = Phone sync
Say ($said -join "`n")
Check 'sync: the PC copy arrives on the phone' ([bool]($said -match 'from_phone=False sync-from-pc-456'))
Check 'sync: nothing was sent back as a new item' (@($said -match '^item ').Count -eq 2)

# A file on the phone: its name shows on the PC, the content comes with Transfer.
$sent = Join-Path $env:RUNNER_TEMP 'report-from-phone.bin'
$bytes = New-Object byte[] 3000000; (New-Object Random 7).NextBytes($bytes); [IO.File]::WriteAllBytes($sent, $bytes)
$downloads = Join-Path $env:USERPROFILE 'Downloads\Tether'
Remove-Item $downloads -Recurse -Force -ErrorAction SilentlyContinue
$offerOut = Join-Path $env:RUNNER_TEMP 'offer.txt'
$offer = Start-Process $ci -PassThru -ArgumentList 'phone', "`"$phoneDir`"", 'offer', "`"$sent`"", '60' -RedirectStandardOutput $offerOut -RedirectStandardError (Join-Path $env:RUNNER_TEMP 'offer-error.txt')
foreach ($i in 1..100) { Start-Sleep -Milliseconds 200; if ((Test-Path $offerOut) -and (Select-String -Path $offerOut -Pattern 'offered' -Quiet)) { break } }
Start-Sleep 1
Check 'sync: a phone file is not fetched by itself' (-not (Test-Path (Join-Path $downloads 'report-from-phone.bin')))
Clear-Target
Open-Popup | Out-Null
Shot 'popup-sync-away' (PopupWindow)
Press 'Enter' # on an item that is still on the phone this means Transfer
$got = Join-Path $downloads 'report-from-phone.bin'
foreach ($i in 1..100) { Start-Sleep -Milliseconds 200; if (Test-Path $got) { break } }
Start-Sleep 2
Shot 'popup-sync-arrived' (PopupWindow)
Check 'sync: Transfer fetches the file into Downloads\Tether, unchanged' (Same-File $sent $got)
Check 'sync: the fetched file is marked as coming from outside' ([bool](Get-Item $got -Stream Zone.Identifier -ErrorAction SilentlyContinue))
Check 'sync: no half-written file is left' (-not (Get-ChildItem $downloads -Filter '*.part' -Force -ErrorAction SilentlyContinue))
[void]$offer.WaitForExit(20000)
Check 'sync: the phone saw the transfer finish' ((Select-String -Path $offerOut -Pattern '^sent' -Quiet))
if (PopupShown) { Press 'Esc' }

# A file on the PC, fetched by the phone.
$mine = Join-Path $env:RUNNER_TEMP 'report-from-pc.bin'
(New-Object Random 11).NextBytes($bytes); [IO.File]::WriteAllBytes($mine, $bytes)
Copy-Item-Text 'set-files' $mine
$phoneFiles = Join-Path $env:RUNNER_TEMP 'tether-phone-files'
Remove-Item $phoneFiles -Recurse -Force -ErrorAction SilentlyContinue
$said = Phone fetch $phoneFiles
if ($script:phoneExit) { Say ($said -join "`n") }
Check 'sync: the phone fetches a PC file, unchanged' (Same-File $mine (Join-Path $phoneFiles 'report-from-pc.bin'))
Measure-Tether 'after sync with a phone' | Out-Null
Start-Sleep 30
$synced = Measure-Tether 'after sync, waiting'
Check 'sync, then waiting: under 60 MB private working set' ($synced.PrivateMB -lt 60)

Stop-Process -Id $target.Id -Force
Stop-Tether
Copy-Item $log (Join-Path $Out 'tether.log') -Force
Check 'log holds nothing that was synced' (-not (Select-String -Path $log -Pattern 'sync-from-|report-from-' -Quiet))
$plain = Get-ChildItem $history -Recurse -File | Where-Object { Select-String -Path $_.FullName -Pattern 'sync-from-|report-from-' -Quiet }
Check 'no synced text or file name readable in the history files' (-not $plain)
Set-Content $cfg $savedSettings -Encoding ascii -NoNewline
Remove-Item (Join-Path $roaming 'phones.json'), (Join-Path $local 'phone-key.bin') -Force -ErrorAction SilentlyContinue
& netsh.exe advfirewall firewall delete rule name="Tether phone link" | Out-Null
Remove-Item $targetFile, $sent, $mine -ErrorAction SilentlyContinue

# 10. Uninstall. Silent, so it must ask nothing and leave a firewall rule alone.
& netsh.exe advfirewall firewall add rule name="Tether phone link" dir=in action=allow program="$exe" profile=private | Out-Null
Start-Process (Join-Path $env:LOCALAPPDATA 'Tether\uninstall.exe') -ArgumentList '/S' -Wait
Start-Sleep 10
Check 'uninstall removes the app' (-not (Test-Path $exe))
Check 'silent uninstall leaves the firewall rule and asks nothing' (HasRule)
& netsh.exe advfirewall firewall delete rule name="Tether phone link" | Out-Null
Check 'uninstall removes the start-with-Windows entry' (-not (Get-ItemProperty $run -Name Tether -ErrorAction SilentlyContinue))
Check 'uninstall gives Win+V back and keeps other letters' ((Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' -Name DisabledHotkeys -ErrorAction SilentlyContinue).DisabledHotkeys -ceq 'E')

if ($script:failed.Count) { throw "Failed checks: $($script:failed -join '; ')" }
# netsh and friends leave their own exit code behind; only the checks above decide.
$global:LASTEXITCODE = 0
