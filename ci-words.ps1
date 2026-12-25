# What Tether's reader makes of the test's picture of writing: the old width and a wider one.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
function Picture($width) {
  $bmp = New-Object System.Drawing.Bitmap $width, 240
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::White)
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
  $font = New-Object System.Drawing.Font 'Segoe UI', 30
  $g.DrawString('Invoice from the orchard 72649183', $font, [System.Drawing.Brushes]::Black, 30, 90)
  $g.Dispose()
  $ms = New-Object IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  , $ms.ToArray()
}
foreach ($width in 640, 900) {
  $png = Picture $width
  $info = New-Object Diagnostics.ProcessStartInfo $Exe, '--read-pictures'
  $info.UseShellExecute = $false; $info.RedirectStandardInput = $true; $info.RedirectStandardOutput = $true
  $p = [Diagnostics.Process]::Start($info)
  $p.StandardInput.BaseStream.Write([BitConverter]::GetBytes([uint32]$png.Length), 0, 4)
  $p.StandardInput.BaseStream.Write($png, 0, $png.Length)
  $p.StandardInput.Close()
  $out = New-Object IO.MemoryStream
  $p.StandardOutput.BaseStream.CopyTo($out)
  $bytes = $out.ToArray()
  "WIDTH $width read: " + [Text.Encoding]::UTF8.GetString($bytes, 5, $bytes.Length - 5)
}
