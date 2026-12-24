# A small window to paste into. Whatever is in its box is mirrored to a file.
param([Parameter(Mandatory)][string]$OutFile)
Add-Type -AssemblyName System.Windows.Forms
$form = New-Object System.Windows.Forms.Form
$form.Text = 'Paste target'
$form.Width = 700; $form.Height = 300
$form.StartPosition = 'Manual'; $form.Left = 40; $form.Top = 40
$box = New-Object System.Windows.Forms.TextBox
$box.Multiline = $true; $box.Dock = 'Fill'
$box.add_TextChanged({ [System.IO.File]::WriteAllText($OutFile, $box.Text) })
$form.Controls.Add($box)
# A multi-line box does not select all by itself; the test clears it that way.
$box.add_KeyDown({ param($s, $e) if ($e.Control -and $e.KeyCode -eq 'A') { $box.SelectAll(); $e.SuppressKeyPress = $true } })
$form.add_Shown({ $form.Activate(); $box.Focus() })
[void]$form.ShowDialog()
