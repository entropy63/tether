# Proof on real Windows that the phone's touchpad and keyboard reach a real window,
# through the real link and controller (the input-probe example), and one real
# reading of the PC. It moves the mouse and types: for the CI machine only. No power
# command is ever sent.
#
#   ./ci/input.ps1 -Out ci-out        the test
#   ... -Window -Log <file> -TextFile <file>   the test window (started by the test)
param(
  [string]$Out = 'ci-out',
  [string]$ProbeExe = 'target/release/examples/input-probe.exe',
  [switch]$Window,
  [string]$Log,
  [string]$TextFile
)
$ErrorActionPreference = 'Stop'

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Desk {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, IntPtr extra);
  [DllImport("user32.dll")] public static extern bool SwapMouseButton(bool swap);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
}
'@
[void][Desk]::SetProcessDPIAware()

# ---- the test window: it writes down what it receives ------------------------
if ($Window) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  # The test reads these files while they are written: try again rather than fail.
  function Retry($write) { foreach ($i in 1..50) { try { & $write; return } catch { Start-Sleep -Milliseconds 10 } } }
  function Note($line) { Retry { [System.IO.File]::AppendAllText($Log, "$line`n") } }
  $form = New-Object System.Windows.Forms.Form
  $form.Text = 'Input target'
  $form.TopMost = $true
  $form.KeyPreview = $true
  $form.StartPosition = 'Manual'; $form.Left = 60; $form.Top = 60
  $form.ClientSize = New-Object System.Drawing.Size 640, 440
  $box = New-Object System.Windows.Forms.TextBox
  $box.Multiline = $true; $box.AcceptsTab = $true; $box.AcceptsReturn = $true
  $box.Font = New-Object System.Drawing.Font 'Segoe UI', 16
  $box.SetBounds(0, 220, 640, 220)
  $pad = New-Object System.Windows.Forms.Panel
  $pad.BackColor = [System.Drawing.Color]::SteelBlue
  $pad.SetBounds(0, 0, 640, 220)
  $form.Controls.Add($box); $form.Controls.Add($pad)
  $pad.add_MouseDown({ param($s, $e) Note "down $($e.Button) $($e.X) $($e.Y)" })
  $pad.add_MouseUp({ param($s, $e) Note "up $($e.Button) $($e.X) $($e.Y)" })
  $pad.add_MouseMove({ param($s, $e) if ($e.Button -ne 'None') { Note "drag $($e.Button) $($e.X) $($e.Y)" } })
  foreach ($c in $pad, $box, $form) { $c.add_MouseWheel({ param($s, $e) Note "wheel $($e.Delta)" }) }
  $form.add_KeyDown({ param($s, $e)
    # Return and Enter are one key under two names; which one is printed varies.
    if ($e.KeyCode -in 'Escape', 'Tab', 'Return', 'Enter', 'Delete', 'Back') { Note "key $($e.KeyCode)" } })
  $box.add_TextChanged({ Retry { [System.IO.File]::WriteAllText($TextFile, $box.Text) } })
  $form.add_Shown({
    $form.Activate(); $box.Focus()
    $a = $pad.PointToScreen([System.Drawing.Point]::Empty)
    $b = $box.PointToScreen([System.Drawing.Point]::Empty)
    Note "rect pad $($a.X) $($a.Y) $($pad.Width) $($pad.Height)"
    Note "rect box $($b.X) $($b.Y) $($box.Width) $($box.Height)"
  })
  [void]$form.ShowDialog()
  return
}

# ---- the test ----------------------------------------------------------------
New-Item -ItemType Directory -Force $Out | Out-Null
$report = Join-Path $Out 'input.txt'
Remove-Item $report -ErrorAction SilentlyContinue
$script:failed = @()
function Say($t) { $t | Tee-Object -FilePath $report -Append | Write-Host }
function Check($name, $ok) { Say ("{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name)); if (-not $ok) { $script:failed += $name } }

$work = Join-Path $env:RUNNER_TEMP 'tether-input'
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $work | Out-Null
$Log = Join-Path $work 'events.txt'
$TextFile = Join-Path $work 'text.txt'

function Events { if (Test-Path $Log) { @(Get-Content $Log) } else { @() } }
# The lines written since the last Forget.
$script:seen = 0
function Fresh { @(Events | Select-Object -Skip $script:seen) }
function Forget { Start-Sleep -Milliseconds 300; $script:seen = @(Events).Count }
function Wait-Line($pattern, $ms = 4000) {
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  do {
    if (@(Fresh) -match $pattern) { return $true }
    Start-Sleep -Milliseconds 50
  } while ($watch.ElapsedMilliseconds -lt $ms)
  return $false
}
function Box-Text { if (Test-Path $TextFile) { [string](Get-Content $TextFile -Raw -Encoding utf8) } else { '' } }
function Wait-Text($expected, $name) {
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  do {
    $got = Box-Text
    if ($got -ceq $expected) { break }
    Start-Sleep -Milliseconds 100
  } while ($watch.ElapsedMilliseconds -lt 4000)
  Check $name ($got -ceq $expected)
  if ($got -cne $expected) {
    Say ("      wanted code points {0}" -f (($expected.ToCharArray() | ForEach-Object { '{0:X4}' -f [int]$_ }) -join ' '))
    Say ("      got    code points {0}" -f (($got.ToCharArray() | ForEach-Object { '{0:X4}' -f [int]$_ }) -join ' '))
  }
}

function Start-Probe($exe, $folder) {
  $info = New-Object System.Diagnostics.ProcessStartInfo
  $info.FileName = $exe
  $info.ArgumentList.Add($folder)
  $info.UseShellExecute = $false
  $info.RedirectStandardInput = $true
  $info.RedirectStandardOutput = $true
  $p = [System.Diagnostics.Process]::Start($info)
  $first = Read-Answer $p 30000
  if ($first -ne 'ready') { throw "the probe did not start: $first" }
  $p
}
function Read-Answer($p, $ms = 15000) {
  $line = $p.StandardOutput.ReadLineAsync()
  if (-not $line.Wait($ms)) { throw 'the probe did not answer' }
  [string]$line.Result
}
function Ask($line, $p = $script:phone) { $p.StandardInput.WriteLine($line); $p.StandardInput.Flush(); (Read-Answer $p).TrimEnd() }
# Events as the phone sends them. Only ASCII goes down the pipe: other characters are
# written as \u escapes.
function Send([object[]]$list, $p = $script:phone) {
  $json = ConvertTo-Json -InputObject @($list) -Compress -Depth 4 -EscapeHandling EscapeNonAscii
  Ask "send $json" $p
}
# Typed, because PowerShell hands an untyped "-40" over as text.
function Move-By([int]$dx, [int]$dy) { @{ 'do' = 'move'; dx = $dx; dy = $dy } }
function Click($button) { @{ 'do' = 'click'; button = $button } }
function Hold($button, [bool]$down) { @{ 'do' = 'button'; button = $button; down = $down } }
function Press($key) { @{ 'do' = 'key'; key = $key } }
function Type-Out($text) { @{ 'do' = 'text'; text = $text } }
function Pointer { $p = New-Object Desk+POINT; [void][Desk]::GetCursorPos([ref]$p); $p }
function To-Pad($x = 320, $y = 110) { [void][Desk]::SetCursorPos($pad.X + $x, $pad.Y + $y); Start-Sleep -Milliseconds 200 }

$targetProcess = $null; $script:phone = $null; $low = $null
try {
  $targetProcess = Start-Process pwsh -PassThru -ArgumentList '-NoProfile', '-STA', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Window', '-Log', "`"$Log`"", '-TextFile', "`"$TextFile`""
  if (-not (Wait-Line '^rect box' 60000)) { throw 'the test window did not appear' }
  $rect = { param($name) $f = (@(Events) -match "^rect $name")[0] -split ' '; @{ X = [int]$f[2]; Y = [int]$f[3]; W = [int]$f[4]; H = [int]$f[5] } }
  $pad = & $rect 'pad'; $box = & $rect 'box'
  $target = [Desk]::FindWindow([NullString]::Value, 'Input target')
  # A tap on Alt lets this script move the focus.
  [Desk]::keybd_event(0x12, 0, 0, [IntPtr]::Zero); [void][Desk]::SetForegroundWindow($target); [Desk]::keybd_event(0x12, 0, 2, [IntPtr]::Zero)
  Start-Sleep 1
  Check 'the test window is in front' ([Desk]::GetForegroundWindow() -eq $target)

  $script:phone = Start-Probe (Resolve-Path $ProbeExe).Path (Join-Path $work 'probe')
  Check 'the state says this PC takes input and tells its readings' ((Ask 'state') -eq 'ok input=true stats=true')

  # Pointer.
  To-Pad
  $from = Pointer
  $said = Send @(Move-By 40 25)
  Start-Sleep -Milliseconds 300
  $to = Pointer
  Say ("NOTE  a move of (40, 25) went ({0}, {1}); answer: {2}" -f ($to.X - $from.X), ($to.Y - $from.Y), $said)
  Check 'the pointer moves right and down' ($said -eq 'ok none' -and $to.X - $from.X -ge 10 -and $to.Y - $from.Y -ge 5)
  $said = Send @(Move-By -40 -25)
  Start-Sleep -Milliseconds 300
  $back = Pointer
  Say ("NOTE  a move of (-40, -25) went ({0}, {1}); answer: {2}" -f ($back.X - $to.X), ($back.Y - $to.Y), $said)
  Check 'and back up and left' ($said -eq 'ok none' -and $back.X -lt $to.X -and $back.Y -lt $to.Y)

  # Clicks and the wheel.
  To-Pad; Forget
  Check 'left click: nothing in the way of a normal window' ((Send @(Click 'left')) -eq 'ok none')
  Check 'left click arrives' ((Wait-Line '^down Left') -and (Wait-Line '^up Left'))
  Start-Sleep -Milliseconds 600; To-Pad 200; Forget
  Send @(Click 'right') | Out-Null
  Check 'right click arrives' ((Wait-Line '^down Right') -and (Wait-Line '^up Right'))
  $wasSwapped = [Desk]::GetSystemMetrics(23) -ne 0
  try {
    [void][Desk]::SwapMouseButton($true); Start-Sleep -Milliseconds 600; To-Pad 440; Forget
    Send @(Click 'left') | Out-Null
    Check 'with swapped buttons, left is still the primary button' ((Wait-Line '^up Left') -and -not (@(Fresh) -match '^(down|up) Right'))
  } finally { [void][Desk]::SwapMouseButton($wasSwapped) }
  To-Pad; Forget
  Send @(@{ 'do' = 'scroll'; dy = -240 }) | Out-Null
  Check 'the wheel turns two notches down' (Wait-Line '^wheel -240$')

  # Drag: hold, move, let go.
  Start-Sleep -Milliseconds 600; To-Pad 100 60; Forget
  Send @(Hold 'left' $true) | Out-Null
  foreach ($i in 1..3) { Send @(Move-By 30 15) | Out-Null; Start-Sleep -Milliseconds 100 }
  Send @() | Out-Null
  Send @(Hold 'left' $false) | Out-Null
  [void](Wait-Line '^up Left')
  $down = @(Fresh) -match '^down Left' | Select-Object -First 1
  $up = @(Fresh) -match '^up Left' | Select-Object -First 1
  Say "NOTE  drag from [$down] to [$up]"
  Check 'a drag arrives: down, moved while held, up further on' (
    $down -and $up -and (@(Fresh) -match '^drag Left') -and
    [int]($up -split ' ')[2] -gt [int]($down -split ' ')[2] -and [int]($up -split ' ')[3] -gt [int]($down -split ' ')[3])

  # Keyboard.
  Start-Sleep -Milliseconds 600
  [void][Desk]::SetCursorPos($box.X + [int]($box.W / 2), $box.Y + [int]($box.H / 2))
  Send @(Click 'left') | Out-Null
  Start-Sleep -Milliseconds 500
  $arabic = -join ([char[]](0x0661, 0x0662, 0x0020, 0x0645, 0x0631, 0x062D, 0x0628, 0x0627))
  $text = "Sample $arabic " + [char]::ConvertFromUtf32(0x1F44B)
  Check 'typing is not blocked' ((Send @(Type-Out $text)) -eq 'ok none')
  Wait-Text $text 'typed text arrives: Latin, Arabic and an emoji'
  Forget
  Send @((Press 'enter'), (Type-Out 'x'), (Press 'tab'), (Type-Out 'yz'), (Press 'backspace')) | Out-Null
  Wait-Text "$text`r`nx`ty" 'Enter, Tab and Backspace do their work'
  # Delete needs the caret before something: click before the first character.
  [void][Desk]::SetCursorPos($box.X + 5, $box.Y + 12); Start-Sleep -Milliseconds 600
  Send @((Click 'left'), (Press 'delete'), (Press 'escape')) | Out-Null
  Wait-Text "$($text.Substring(1))`r`nx`ty" 'Delete removes the character after the caret'
  foreach ($key in '(Return|Enter)', 'Tab', 'Back', 'Delete', 'Escape') { Check "the $key key arrives" (Wait-Line "^key $key$") }

  # A held button is let go when the connection drops.
  Start-Sleep -Milliseconds 600; To-Pad 150 90; Forget
  Send @(Hold 'left' $true) | Out-Null
  Check 'holding: the button goes down and stays' ((Wait-Line '^down Left') -and -not (Wait-Line '^up Left' 1000))
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  [void](Ask 'drop')
  $released = Wait-Line '^up Left' 1500
  Say ("NOTE  released {0} ms after the connection was dropped" -f $watch.ElapsedMilliseconds)
  Check 'a held button is let go when the connection drops' $released
  Check 'the probe connects again' ((Ask 'open') -eq 'ok')

  # And when the phone falls silent.
  Start-Sleep -Milliseconds 600; To-Pad 300 90; Forget
  Send @(Hold 'left' $true) | Out-Null
  foreach ($i in 1..5) { Start-Sleep 1; Send @() | Out-Null }
  Check 'the button stays held while the phone says it is there' (-not (@(Fresh) -match '^up Left'))
  $watch = [System.Diagnostics.Stopwatch]::StartNew()
  $released = Wait-Line '^up Left' 6000
  Say ("NOTE  released {0} ms after the phone went silent" -f $watch.ElapsedMilliseconds)
  Check 'a held button is let go after 3 s of silence' ($released -and $watch.ElapsedMilliseconds -ge 2000)

  # A program with less rights than the window must be told, and nothing gets in:
  # the same probe, marked to run at low integrity, stands for Tether under an
  # administrator window.
  $lowDir = Join-Path $env:USERPROFILE 'AppData\LocalLow\tether-input'
  New-Item -ItemType Directory -Force $lowDir | Out-Null
  $lowExe = Join-Path $work 'input-probe-low.exe'
  Copy-Item $ProbeExe $lowExe
  & icacls.exe $lowExe /setintegritylevel Low | Out-Null
  $low = Start-Probe $lowExe $lowDir
  Start-Sleep -Milliseconds 600; To-Pad; Forget
  $before = Box-Text
  $clicked = Send @(Click 'left') $low
  $typed = Send @(Type-Out 'no') $low
  Start-Sleep 1
  Say "NOTE  from the low-rights probe: click '$clicked', typing '$typed'"
  Check 'input to a window with more rights is reported as blocked' ($clicked -eq 'ok admin_window' -and $typed -eq 'ok admin_window')
  Check 'and Windows indeed lets nothing in' (-not (@(Fresh) -match '^(down|up) ') -and (Box-Text) -ceq $before)

  # One real reading of the PC.
  $said = Ask 'stats'
  $parts = $said -split ' ', 3
  Check 'the PC answers with its readings' ($parts[0] -eq 'ok')
  $ms = [int]$parts[1]
  Say "STATS $($parts[2])"
  Say "TIME  one reading through the link: $ms ms"
  $s = $parts[2] | ConvertFrom-Json
  Check 'the reading takes a few seconds at most' ($ms -lt 5000)
  Check 'processor use is a percentage' ($null -ne $s.cpu_percent -and $s.cpu_percent -le 100)
  Check 'processor speed is plausible' ($s.cpu_mhz -ge 500 -and $s.cpu_mhz -le 8000)
  Check 'no processor temperature is made up' ($null -eq $s.cpu_celsius)
  Check 'memory is plausible' ($s.memory.used -gt 0 -and $s.memory.used -lt $s.memory.total -and $s.memory.total -gt 1GB)
  $drive = Get-CimInstance Win32_LogicalDisk -Filter "DeviceID='$($env:SystemDrive)'"
  Check 'the system drive is the right one, with its real size' (
    $s.disk_name -ceq $env:SystemDrive -and [math]::Abs($s.disk.total - $drive.Size) -lt 1GB -and $s.disk.used -gt 0 -and $s.disk.used -lt $s.disk.total)
  Check 'network speeds are there' ($null -ne $s.net_down -and $null -ne $s.net_up -and $s.net_down -lt 2e10)
  $up = [Environment]::TickCount64 / 1000
  Check 'time since Windows started matches' ([math]::Abs($s.uptime_secs - $up) -lt 30)
  $card = (Get-CimInstance Win32_VideoController | ForEach-Object Name) -join ', '
  Say "NOTE  graphics: Windows lists [$card]; the reading has name [$($s.gpu_name)], use [$($s.gpu_percent)], temperature [$($s.gpu_celsius)]"
  Check 'graphics readings, where there are any, are plausible' (
    ($null -eq $s.gpu_percent -or $s.gpu_percent -le 100) -and ($null -eq $s.gpu_celsius -or ($s.gpu_celsius -ge 1 -and $s.gpu_celsius -le 150)))
} catch {
  Say "      $_"
  Check 'the test ran to its end' $false
} finally {
  foreach ($p in $script:phone, $low) {
    if ($p -and -not $p.HasExited) { try { $p.StandardInput.WriteLine('quit') } catch { }; if (-not $p.WaitForExit(5000)) { $p.Kill() } }
  }
  if ($targetProcess -and -not $targetProcess.HasExited) { Stop-Process -Id $targetProcess.Id -Force }
  Remove-Item (Join-Path $env:USERPROFILE 'AppData\LocalLow\tether-input') -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed.Count) { Say "$($script:failed.Count) failed"; exit 1 }
Say 'all passed'
