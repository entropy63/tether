# Puts things on the clipboard, or looks at it, as another program would. Run with
# Windows PowerShell and -STA (the clipboard needs that).
param([Parameter(Mandatory)][string]$Op, [string]$Value)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$clip = [System.Windows.Forms.Clipboard]
switch ($Op) {
  'set-text' { $clip::SetText($Value) }
  'set-private' {
    # What password managers do.
    $data = New-Object System.Windows.Forms.DataObject
    $data.SetText($Value)
    $data.SetData('ExcludeClipboardContentFromMonitorProcessing', (New-Object System.IO.MemoryStream(, [byte[]](0, 0, 0, 0))))
    $clip::SetDataObject($data, $true)
  }
  'set-image' {
    $bmp = New-Object System.Drawing.Bitmap 320, 200
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::FromArgb(91, 77, 224))
    $g.FillEllipse([System.Drawing.Brushes]::White, 60, 40, 200, 120)
    $g.Dispose()
    $clip::SetImage($bmp)
  }
  'set-words' {
    # A picture of some writing, for the search inside pictures.
    # Wide enough that nothing is cut off at the edge.
    $bmp = New-Object System.Drawing.Bitmap 900, 240
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::White)
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
    $font = New-Object System.Drawing.Font 'Segoe UI', 30
    $g.DrawString($Value, $font, [System.Drawing.Brushes]::Black, 30, 90)
    $font.Dispose(); $g.Dispose()
    $clip::SetImage($bmp)
  }
  'set-files' {
    $list = New-Object System.Collections.Specialized.StringCollection
    foreach ($f in $Value -split '\|') { [void]$list.Add($f) }
    $clip::SetFileDropList($list)
  }
  'get-text' { $clip::GetText() }
  'get-image' { if ($clip::ContainsImage()) { $i = $clip::GetImage(); "$($i.Width)x$($i.Height)" } else { 'none' } }
  'get-files' { ($clip::GetFileDropList() | ForEach-Object { $_ }) -join '|' }
  'clear' { $clip::Clear() }
}
