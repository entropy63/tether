# The two real halves against each other: the installed PC app, and the phone app's own
# code (tether-jni, through examples/real-phone) on the same machine. Pairing is done as a
# person does it: the code is read off the screen and Allow is pressed.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$report = Join-Path $Out 'real.txt'
$script:failed = @()
function Say($t) { $t | Tee-Object -FilePath $report -Append | Write-Host }
function Check($name, $ok) { Say ("{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name)); if (-not $ok) { $script:failed += $name } }

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@
[void][Win]::SetProcessDPIAware()

function SettingsWindow { [Win]::FindWindow([NullString]::Value, 'Tether settings') }
function PopupWindow { [Win]::FindWindow([NullString]::Value, 'Tether clipboard') }
function PopupShown { $h = PopupWindow; $h -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($h) }
function Stop-Tether { Stop-Process -Name tether -Force -ErrorAction SilentlyContinue; Start-Sleep 3 }
function Start-Tether { Start-Process $exe -ArgumentList '--autostart'; Start-Sleep 12 }
function Shot($name, $h) {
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
# A button or switch of the settings window, by the start of its name.
function Find-Ui($name) {
  foreach ($i in 1..30) {
    try {
      $window = [System.Windows.Automation.AutomationElement]::FromHandle((SettingsWindow))
      $all = $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
      foreach ($e in $all) {
        $c = $e.Current
        if ($c.Name.StartsWith($name) -and $c.ControlType -in [System.Windows.Automation.ControlType]::Button, [System.Windows.Automation.ControlType]::CheckBox) { return $e }
      }
    } catch { }
    Start-Sleep -Milliseconds 500
  }
  return $null
}
function Invoke-Ui($name) {
  $e = Find-Ui $name
  if (-not $e) { Say "NOTE  no button '$name'"; return $false }
  $pattern = $null
  if ($e.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) { $pattern.Toggle() }
  else { $e.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
  Start-Sleep 3
  return $true
}
function Key([byte]$vk, [switch]$Up) { [Win]::keybd_event($vk, 0, $(if ($Up) { 2 } else { 0 }), [IntPtr]::Zero) }
function Open-Popup {
  if (PopupShown) { Press 27 }
  foreach ($k in 0x5B, 0x12, 0x56) { Key $k }
  foreach ($i in 1..30) { if (PopupShown) { break }; Start-Sleep -Milliseconds 100 }
  foreach ($k in 0x56, 0x12, 0x5B) { Key $k -Up }
  Start-Sleep -Milliseconds 900
}
function Press([byte]$vk) { Key $vk; Start-Sleep -Milliseconds 20; Key $vk -Up; Start-Sleep -Milliseconds 300 }
function Clip($op, $value) {
  $a = @('-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', 'ci/clip.ps1', '-Op', $op)
  if ($value) { $a += @('-Value', $value) }
  & powershell.exe @a
}
function PcCopy($op, $value) { Clip $op $value | Out-Null; Start-Sleep -Milliseconds 1500 }
function PcText { (Clip 'get-text') -join '' }
# Search the popup for letters and digits and paste what is found. With nothing found,
# the clipboard keeps the marker.
function Paste-Found($query) {
  PcCopy 'set-text' 'nothing-found'
  Open-Popup
  foreach ($c in $query.ToUpper().ToCharArray()) { Press ([byte][char]$c) }
  Start-Sleep 1; Press 13; Start-Sleep 2
  if (PopupShown) { Press 27 }
  PcText
}

$drv = (Resolve-Path 'target\release\examples\real-phone.exe').Path
$phone = Join-Path $env:RUNNER_TEMP 'real-phone'
$files = Join-Path $env:RUNNER_TEMP 'real-files'
New-Item -ItemType Directory -Force $files | Out-Null
function Phone { $said = & $drv @args 2>&1 | ForEach-Object { "$_" }; @($said) }
function Phone-Say { $said = Phone @args; $said | ForEach-Object { Say "      $_" }; $said }
# The rows of the last list the driver printed.
function Rows($said) { $line = @($said | Where-Object { $_ -match '"items"' }) | Select-Object -Last 1; if ($line) { @((ConvertFrom-Json $line).ok.items) } else { @() } }
function Has($said, $text) { [bool](Rows $said | Where-Object { $_.preview -ceq $text }) }
function Err($said) { $line = @($said | Where-Object { $_ -match '"error"' }) | Select-Object -First 1; if ($line) { (ConvertFrom-Json ($line -replace ' after \d+ pieces$')).error } else { '' } }
function Random-File($name, $size, $seed) {
  $path = Join-Path $files $name
  $bytes = New-Object byte[] $size; (New-Object Random $seed).NextBytes($bytes); [IO.File]::WriteAllBytes($path, $bytes)
  $path
}
function Same-File($a, $b) { (Test-Path $b) -and ((Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash) }

Start-Process $Setup -ArgumentList '/S' -Wait
$exe = Join-Path $env:LOCALAPPDATA 'Tether\tether.exe'
$log = Join-Path $env:LOCALAPPDATA 'app.tether.pc\logs\tether.log'
$downloads = Join-Path $env:USERPROFILE 'Downloads\Tether'

# 1. Pairing, as a person does it.
Start-Process $exe
foreach ($i in 1..60) { if ([Win]::IsWindowVisible((SettingsWindow))) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep 2
[void](Invoke-Ui 'Phones')
[void](Invoke-Ui 'Show the code')
[void](Invoke-Ui 'Allow and show the code')
Start-Sleep 4
Shot 'pair-code' (SettingsWindow)
$code = (& $drv qr (Join-Path $Out 'pair-code.png')) -join ''
Check 'the pairing code on the screen can be read' ($code.StartsWith('tether1:'))
# The picture holds the one-time code: not kept.
Remove-Item (Join-Path $Out 'pair-code.png')
$pairOut = Join-Path $env:RUNNER_TEMP 'pair.txt'
$pairing = Start-Process $drv -PassThru -ArgumentList 'pair', "`"$phone`"", "`"$code`"" -RedirectStandardOutput $pairOut
Start-Sleep 5
Shot 'pair-asking' (SettingsWindow)
[void](Invoke-Ui 'Allow')
[void]$pairing.WaitForExit(20000)
Get-Content $pairOut | ForEach-Object { Say "      $_" }
Check 'pairing: the phone is let in after Allow is pressed' ((Get-Content $pairOut -Raw) -match '^paired')
Shot 'pair-done' (SettingsWindow)
[void][Win]::PostMessage((SettingsWindow), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
Start-Sleep 3

# 2. Text both ways.
PcCopy 'set-text' 'from-pc-first-111'
$said = Phone-Say sync $phone
Check 'text: a PC copy arrives on the phone' (Has $said 'from-pc-first-111')
$said = Phone-Say text $phone 'from-phone-222'
Start-Sleep 2
Check 'text: a phone copy becomes the PC clipboard' ((PcText) -ceq 'from-phone-222')

# 3. How long a PC copy takes to wake a waiting phone.
$waitOut = Join-Path $env:RUNNER_TEMP 'wait.txt'
Phone sync $phone | Out-Null
$waiting = Start-Process $drv -PassThru -ArgumentList 'call', "`"$phone`"", '"{\"op\":\"wait\",\"handle\":\"$H\",\"secs\":30}"' -RedirectStandardOutput $waitOut
Start-Sleep 3
$watch = [System.Diagnostics.Stopwatch]::StartNew()
Clip 'set-text' 'instant-333' | Out-Null
$done = $waiting.WaitForExit(40000)
Say ("TIME  PC copy until the waiting phone hears of it: {0:N0} ms (with the test's own copy step)" -f $watch.ElapsedMilliseconds)
Get-Content $waitOut | ForEach-Object { Say "      $_" }
Check 'instant: a waiting phone hears of a PC copy within 5 seconds' ($done -and $watch.ElapsedMilliseconds -lt 5000 -and (Get-Content $waitOut -Raw) -match '"changes":true')
$said = Phone sync $phone
Check 'instant: and gets it' (Has $said 'instant-333')

# 4. Pictures both ways.
PcCopy 'set-image' ''
$said = Phone-Say sync $phone
$image = @(Rows $said | Where-Object { $_.width -eq 320 -and $_.height -eq 200 }) | Select-Object -First 1
Check 'picture: a PC picture arrives on the phone' ([bool]$image -and -not $image.away)
if ($image) {
  $got = Join-Path $files 'from-pc.png'
  Phone picture-out $phone $image.id $got | Out-Null
  $b = [System.Drawing.Image]::FromFile($got); Check 'picture: it opens, at the right size' ($b.Width -eq 320 -and $b.Height -eq 200); $b.Dispose()
}
$png = Join-Path $files 'from-phone.png'
$bmp = New-Object System.Drawing.Bitmap 400, 300
$g = [System.Drawing.Graphics]::FromImage($bmp); $g.Clear([System.Drawing.Color]::SeaGreen); $g.Dispose(); $bmp.Save($png); $bmp.Dispose()
Clip 'clear' | Out-Null
Phone-Say picture $phone $png | Out-Null
Start-Sleep 3
Check 'picture: a phone picture becomes the PC clipboard' ((Clip 'get-image') -eq '400x300')

# 5. A PC file, fetched by the phone.
$mine = Random-File 'report-from-pc.bin' 3000000 11
PcCopy 'set-files' $mine
$said = Phone-Say sync $phone
$row = @(Rows $said | Where-Object { $_.preview -ceq 'report-from-pc.bin' }) | Select-Object -First 1
Check 'file: a PC file is listed on the phone, not yet fetched' ([bool]$row -and $row.away)
$into = Join-Path $files 'phone-got'
$said = Phone-Say download $phone $row.id $into 0
Check 'file: the phone fetches it, unchanged' (Same-File $mine (Join-Path $into 'report-from-pc.bin'))

# 6. A phone file, fetched with Transfer on the PC.
$sent = Random-File 'report-from-phone.bin' 3000000 7
$said = Phone-Say file $phone $sent
$row = @(Rows $said | Where-Object { $_.preview -ceq 'report-from-phone.bin' }) | Select-Object -First 1
Remove-Item $downloads -Recurse -Force -ErrorAction SilentlyContinue
Open-Popup
Shot 'popup-away' (PopupWindow)
Press 13
Start-Sleep 2
$said = Phone-Say upload $phone $row.id 0
Start-Sleep 3
Check 'file: Transfer on the PC brings it into Downloads\Tether, unchanged' (Same-File $sent (Join-Path $downloads 'report-from-phone.bin'))
if (PopupShown) { Press 27 }

# 7. The connection is lost: the PC app is stopped.
Stop-Tether
$said = Phone-Say text $phone 'while-pc-off-444'
Check 'lost connection: the phone says the PC cannot be reached' ((Err $said) -eq 'unreachable')
Start-Tether
PcCopy 'set-text' 'after-restart-555'
$said = Phone-Say sync $phone
Check 'recovery: what the PC copied arrives' (Has $said 'after-restart-555')
Start-Sleep 2
Open-Popup
Shot 'popup-recovered' (PopupWindow)
Press 27
$history = (Phone sync $phone)
Check 'recovery: the phone still holds its own copy' (Has $history 'while-pc-off-444')

# 8. A transfer cut in the middle, both ways, and taken up again.
$big = Random-File 'big-from-pc.bin' 40000000 5
PcCopy 'set-files' $big
$said = Phone-Say sync $phone
$row = @(Rows $said | Where-Object { $_.preview -ceq 'big-from-pc.bin' }) | Select-Object -First 1
$into = Join-Path $files 'phone-got-big'
$said = Phone-Say download $phone $row.id $into 200
Check 'cut download: it was under way' (($said -join ' ') -match '"going".*after 200 pieces')
Stop-Tether
$said = Phone-Say download $phone $row.id $into 0
Check 'cut download: no finished-looking file while the PC is away' (-not (Test-Path (Join-Path $into 'big-from-pc.bin')))
Start-Tether
$said = Phone-Say download $phone $row.id $into 0
Check 'cut download: it is taken up again and ends unchanged' (Same-File $big (Join-Path $into 'big-from-pc.bin'))

$big = Random-File 'big-from-phone.bin' 40000000 9
$said = Phone-Say file $phone $big
$row = @(Rows $said | Where-Object { $_.preview -ceq 'big-from-phone.bin' }) | Select-Object -First 1
Open-Popup
Press 13
Start-Sleep 2
if (PopupShown) { Press 27 }
$said = Phone-Say upload $phone $row.id 200
Check 'cut upload: it was under way' (($said -join ' ') -match '"going".*after 200 pieces')
# The connection alone is lost (the phone's process has ended): a new one carries on.
$said = Phone-Say upload $phone $row.id 100
Check 'cut upload: a new connection carries on' (($said -join ' ') -match '"going","total":40000000\}\} after 100 pieces')
Stop-Tether
Check 'cut upload: no finished-looking file while the PC is down' (-not (Test-Path (Join-Path $downloads 'big-from-phone.bin')))
Start-Tether
$said = Phone-Say upload $phone $row.id 0
if (($said -join ' ') -match '"cancelled"') {
  # A restarted PC does not remember that Transfer was pressed: press it again.
  Say 'NOTE  after the restart Transfer had to be pressed again'
  Open-Popup; Press 13; Start-Sleep 2; if (PopupShown) { Press 27 }
  $said = Phone-Say upload $phone $row.id 0
}
Start-Sleep 3
# 889 pieces in all: far fewer the second time means it went on from where it was.
Say ("NOTE  pieces sent after the restart: {0}" -f (($said -join ' ') -replace '.*after (\d+) pieces.*', '$1'))
Check 'cut upload: it ends unchanged in Downloads\Tether' (Same-File $big (Join-Path $downloads 'big-from-phone.bin'))
Check 'cut upload: no half-written file is left' (-not (Get-ChildItem $downloads -Filter '*.part' -Force -ErrorAction SilentlyContinue))

# 9. Sync switched off and on, on the PC.
Start-Process $exe
foreach ($i in 1..60) { if ([Win]::IsWindowVisible((SettingsWindow))) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep 2
[void](Invoke-Ui 'Clipboard')
Check 'PC switch: it can be turned off' (Invoke-Ui 'Sync with phone')
Shot 'sync-off' (SettingsWindow)
PcCopy 'set-text' 'copied-while-off-666'
$said = Phone-Say text $phone 'phone-while-pc-off-777'
Check 'PC switch off: the phone is told sync is off' ((Err $said) -eq 'off')
Start-Sleep 2
Check 'PC switch off: a phone copy does not reach the PC' ((PcText) -ceq 'copied-while-off-666')
Check 'PC switch: it can be turned on again' (Invoke-Ui 'Sync with phone')
$said = Phone-Say sync $phone
Check 'PC switch on again: what the PC copied while off stays on the PC' (-not (Has $said 'copied-while-off-666'))
Start-Sleep 2
Open-Popup
Shot 'popup-on-again' (PopupWindow)
Press 27
PcCopy 'set-text' 'on-again-888'
$said = Phone-Say sync $phone
Check 'PC switch on again: new copies cross' (Has $said 'on-again-888')
Say ("NOTE  the phone's copy made while the PC's switch was off is on the PC afterwards: {0}" -f ((Paste-Found '777') -ceq 'phone-while-pc-off-777'))
Start-Process $exe
foreach ($i in 1..60) { if ([Win]::IsWindowVisible((SettingsWindow))) { break }; Start-Sleep -Milliseconds 500 }
[void][Win]::PostMessage((SettingsWindow), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)

# 10. Sync switched off and on, on the phone.
Phone call $phone '{\"op\":\"sharing\",\"on\":false}' '{\"op\":\"add_text\",\"text\":\"phone-private-999\",\"private\":false}' | Out-Null
Phone-Say sync $phone | Out-Null
PcCopy 'set-text' 'pc-marker-aaa'
Phone call $phone '{\"op\":\"sharing\",\"on\":true}' | Out-Null
$said = Phone-Say text $phone 'phone-on-again-bbb'
Start-Sleep 3
Open-Popup
Shot 'popup-phone-switch' (PopupWindow)
Press 27
Check 'phone switch on again: new copies cross' ((PcText) -ceq 'phone-on-again-bbb')
Check 'phone switch: the search used below does find a phone copy' ((Paste-Found 'again') -match 'again')
Check 'phone switch off: what was copied then never reaches the PC' ((Paste-Found '999') -ceq 'nothing-found')

# 11. The phone's keyboard and mouse, into a real window.
$typed = Join-Path $files 'typed.txt'
$window = Join-Path $files 'target.ps1'
@'
param($Out)
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form; $f.Text = 'Real target'; $f.Width = 640; $f.Height = 240; $f.TopMost = $true
$t = New-Object Windows.Forms.TextBox; $t.Multiline = $true; $t.Dock = 'Fill'
$t.add_TextChanged({ [IO.File]::WriteAllText($Out, $t.Text, [Text.Encoding]::UTF8) })
$f.Controls.Add($t); $f.add_Shown({ $f.Activate(); $t.Focus() })
[void]$f.ShowDialog()
'@ | Set-Content $window -Encoding UTF8
$target = Start-Process powershell.exe -PassThru -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', "`"$window`"", '-Out', "`"$typed`""
Start-Sleep 8
$hwnd = [Win]::FindWindow([NullString]::Value, 'Real target')
[Win]::keybd_event(0x12, 0, 0, [IntPtr]::Zero); [void][Win]::SetForegroundWindow($hwnd); [Win]::keybd_event(0x12, 0, 2, [IntPtr]::Zero)
Start-Sleep 1
$events = Join-Path $files 'events.json'
$arabic = -join [char[]](0x645, 0x631, 0x62d, 0x628, 0x627)
$words = "typed-by-phone $arabic"
# As a person does it: the pointer is over the box, the phone clicks, then types.
$r = New-Object Win+RECT
[void][Win]::GetWindowRect($hwnd, [ref]$r)
[void][Win]::SetCursorPos([int](($r.L + $r.R) / 2), [int](($r.T + $r.B) / 2))
[IO.File]::WriteAllText($events, (ConvertTo-Json -Compress -InputObject @(@{ 'do' = 'click'; button = 'left' })))
Phone-Say input $phone $events | Out-Null
Start-Sleep 1
Say ("NOTE  the window to type into is in front: {0}" -f ([Win]::GetForegroundWindow() -eq $hwnd))
[IO.File]::WriteAllText($events, (ConvertTo-Json -Compress -InputObject @(@{ 'do' = 'text'; text = $words })))
$said = Phone-Say input $phone $events
Start-Sleep 3
$got = if (Test-Path $typed) { [IO.File]::ReadAllText($typed).TrimStart([char]0xFEFF) } else { '' }
Say ("NOTE  the box holds {0} characters: {1}" -f $got.Length, (($got.ToCharArray() | ForEach-Object { '{0:x}' -f [int]$_ }) -join ' '))
Shot 'typed' $hwnd
Check 'keyboard: what the phone types, English and Arabic, appears in the window' ($got -ceq $words)
Check 'keyboard: the phone is told nothing is in the way' (($said -join ' ') -match '"blocked":null')
[void]$target.CloseMainWindow(); if (-not $target.WaitForExit(5000)) { Stop-Process -Id $target.Id -Force }

# 12. The PC's readings.
$said = Phone-Say stats $phone
$line = @($said | Where-Object { $_ -match '"ok"' }) | Select-Object -Last 1
$s = if ($line) { (ConvertFrom-Json $line).ok } else { $null }
Check 'stats: the phone gets memory, disk and uptime' ([bool]$s -and $s.memory -and $s.disk -and $s.uptime_secs -gt 0)

# 13. Find my phone, from the PC's Phones page.
$waitFile = Join-Path $files 'ring.txt'
$waiting = Start-Process $drv -PassThru -ArgumentList 'wait', "`"$phone`"", '90' -RedirectStandardOutput $waitFile
Start-Process $exe
foreach ($i in 1..60) { if ([Win]::IsWindowVisible((SettingsWindow))) { break }; Start-Sleep -Milliseconds 500 }
Start-Sleep 2
[void](Invoke-Ui 'Phones')
Start-Sleep 2
Check 'find: the Ring button can be pressed' (Invoke-Ui 'Ring Test phone')
$answered = $waiting.WaitForExit(30000)
Get-Content $waitFile | ForEach-Object { Say "      $_" }
Check 'find: the waiting phone is told to ring' ($answered -and (Get-Content $waitFile -Raw) -match '"ring":\d+')
Start-Sleep 1
Shot 'ringing' (SettingsWindow)
if (-not $answered) { Stop-Process -Id $waiting.Id -Force }

Stop-Tether
Copy-Item $log (Join-Path $Out 'tether.log') -Force
Check 'log holds nothing that was synced' (-not (Select-String -Path $log -Pattern 'from-pc|from-phone|while-|instant-|report-|tether1:' -Quiet))
Check 'log holds nothing that was typed' (-not (Select-String -Path $log -Pattern 'typed-by-phone' -Quiet))
Say "DONE  failed: $($script:failed.Count)"
if ($script:failed.Count) { throw "Failed checks: $($script:failed -join '; ')" }
