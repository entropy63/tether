# Held Ctrl, Alt, Shift and Win from a pretend phone to real Windows, through the
# real link and controller (the input-probe example). It opens a window of its own
# and types only into that; it stops if any other window is in front. It opens the
# Start menu once and closes it. The clipboard is not touched. About one minute;
# leave the mouse and keyboard alone meanwhile.
#
#   powershell -ExecutionPolicy Bypass -File keys-check.ps1 -ProbeExe .\input-probe.exe
param([string]$ProbeExe = '.\input-probe.exe')
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Keys2 {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
}
'@
[void][Keys2]::SetProcessDPIAware()

$script:failed = 0
function Check($name, $ok) { Write-Host ("{0}  {1}" -f ($(if ($ok) { 'PASS' } else { 'FAIL' }), $name)); if (-not $ok) { $script:failed++ } }
function Pump($ms) {
  $until = [DateTime]::Now.AddMilliseconds($ms)
  do { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 15 } while ([DateTime]::Now -lt $until)
}
function Down($vk) { ([Keys2]::GetAsyncKeyState($vk) -band 0x8000) -ne 0 }
$LShift = 0xA0; $LCtrl = 0xA2; $LAlt = 0xA4; $LWin = 0x5B

$folder = Join-Path $env:TEMP "tether-keys-check-$PID"
$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = (Resolve-Path $ProbeExe).Path
$info.Arguments = "`"$folder`""
$info.UseShellExecute = $false
$info.RedirectStandardInput = $true
$info.RedirectStandardOutput = $true
$info.CreateNoWindow = $true
$probe = [System.Diagnostics.Process]::Start($info)

function Ask($line) {
  $probe.StandardInput.WriteLine($line); $probe.StandardInput.Flush()
  $said = $probe.StandardOutput.ReadLine()
  if ($said -notlike 'ok*') { throw "the probe said '$said' to '$line'" }
}
function InFront { [Keys2]::GetForegroundWindow() -eq $form.Handle }
function Send($events) {
  if (-not (InFront)) { throw 'Stopping: another window is in front.' }
  Ask "send [$events]"
  Pump 500
}
function Hold($key, $down) { '{"do":"hold","modifier":"' + $key + '","down":' + "$down".ToLower() + '}' }
function Press($key) { '{"do":"key","key":"' + $key + '"}' }

$form = New-Object System.Windows.Forms.Form
$form.Text = 'Tether key check'
$form.TopMost = $true
$form.StartPosition = 'CenterScreen'
$form.ClientSize = New-Object System.Drawing.Size 520, 160
$box = New-Object System.Windows.Forms.TextBox
$box.Multiline = $true
$box.Font = New-Object System.Drawing.Font 'Segoe UI', 16
$box.Dock = 'Fill'
# In Windows PowerShell this box does not select all on Ctrl+A by itself.
$box.add_KeyDown({ param($s, $e) if ($e.Control -and $e.KeyCode -eq 'A') { $box.SelectAll(); $e.SuppressKeyPress = $true } })
$form.Controls.Add($box)

try {
  if ($probe.StandardOutput.ReadLine() -ne 'ready') { throw 'the probe did not start' }
  $form.Show(); Pump 800
  # The letter keys below are read as this window's layout has them.
  $english = [System.Windows.Forms.InputLanguage]::InstalledInputLanguages | Where-Object { $_.Culture.Name -like 'en-*' } | Select-Object -First 1
  if ($english) { [System.Windows.Forms.InputLanguage]::CurrentInputLanguage = $english; Pump 200 }
  [void][Keys2]::SetForegroundWindow($form.Handle); Pump 300
  # A click is what always brings a window forward.
  $middle = $box.PointToScreen((New-Object System.Drawing.Point 260, 80))
  [void][Keys2]::SetCursorPos($middle.X, $middle.Y)
  [Keys2]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); [Keys2]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Pump 500
  if (-not (InFront)) { throw 'Stopping: the check window could not be brought to the front.' }
  foreach ($vk in $LShift, $LCtrl, $LAlt, $LWin) { if (Down $vk) { throw 'Stopping: a key is being held on this PC.' } }

  # Ctrl and A selects everything, so what is typed next replaces it.
  $box.Text = 'old words'; $box.Select(0, 0); Pump 200
  Send "$(Hold ctrl $true),$(Press a),$(Hold ctrl $false)"
  Send '{"do":"text","text":"new"}'
  Check 'Ctrl held with A selects all' ($box.Text -ceq 'new')
  Check 'Ctrl is up again' (-not (Down $LCtrl))

  # Shift held over several messages, then let go.
  $box.Clear()
  Send (Hold shift $true)
  Check 'Shift stays down between messages' (Down $LShift)
  Send (Press b)
  Send (Hold shift $false)
  Send (Press b)
  Check 'Shift gives a capital only while held' ($box.Text -ceq 'Bb')

  # Alt let go with nothing pressed, in a later message: no window menu, so the
  # next key still arrives.
  $box.Clear()
  Send (Hold alt $true)
  Send (Hold alt $false)
  Send (Press x)
  Check 'Alt held and let go alone opens no menu' ($box.Text -ieq 'x')

  # The same for Win and the Start menu.
  $box.Clear()
  Send (Hold win $true)
  Send (Hold win $false)
  Pump 1000
  Check 'Win held and let go alone opens no Start menu' (InFront)

  # A tap, both in one message, does open it. This also shows the check above can fail.
  if (InFront) {
    Ask "send [$(Hold win $true),$(Hold win $false)]"; Pump 1500
    Check 'a Win tap opens the Start menu' (-not (InFront))
    if (-not (InFront)) { Ask "send [$(Press escape)]"; Pump 1500 }
    if (-not (InFront)) { [void][Keys2]::SetForegroundWindow($form.Handle); Pump 500 }
  }

  # Silence: the PC lets go by itself after 3 seconds.
  Send (Hold ctrl $true)
  Check 'Ctrl is down' (Down $LCtrl)
  Pump 5000
  Check 'a silent phone: Ctrl is let go' (-not (Down $LCtrl))

  # A lost connection lets go as well.
  Send (Hold shift $true)
  Ask 'drop'; Pump 1500
  Check 'a lost connection: Shift is let go' (-not (Down $LShift))
} catch {
  Write-Host "STOPPED  $($_.Exception.Message)"
  $script:failed++
} finally {
  # The probe lets everything go when it ends.
  try { $probe.StandardInput.WriteLine('quit'); $probe.StandardInput.Close() } catch { }
  if (-not $probe.WaitForExit(5000)) { $probe.Kill() }
  Start-Sleep -Milliseconds 500
  foreach ($k in @(@('Shift', $LShift), @('Ctrl', $LCtrl), @('Alt', $LAlt), @('Win', $LWin))) {
    if (Down $k[1]) { Write-Host "FAIL  $($k[0]) is still down: press and release it on the keyboard"; $script:failed++ }
  }
  $form.Dispose()
  Remove-Item $folder -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "DONE  failed: $($script:failed)"
if ($script:failed) { exit 1 }
