# Adds Windows' Arabic text reader, then gives Tether's own reader process a picture.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$word = -join [char[]](0x0645, 0x0631, 0x062D, 0x0628, 0x0627)            # "marhaba"
$sentence = $word + ' ' + (-join [char[]](0x0628, 0x0627, 0x0644, 0x0639, 0x0627, 0x0644, 0x0645))
function Picture($text, $rtl) {
  $bmp = New-Object System.Drawing.Bitmap 700, 220
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::White)
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
  $font = New-Object System.Drawing.Font 'Segoe UI', 36
  $format = New-Object System.Drawing.StringFormat
  if ($rtl) { $format.FormatFlags = [System.Drawing.StringFormatFlags]::DirectionRightToLeft }
  $g.DrawString($text, $font, [System.Drawing.Brushes]::Black, (New-Object System.Drawing.RectangleF 20, 60, 660, 100), $format)
  $g.Dispose()
  $ms = New-Object IO.MemoryStream
  $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  , $ms.ToArray()
}
function Read-WithTether($png) {
  $info = New-Object Diagnostics.ProcessStartInfo $Exe, '--read-pictures'
  $info.UseShellExecute = $false; $info.RedirectStandardInput = $true; $info.RedirectStandardOutput = $true
  $p = [Diagnostics.Process]::Start($info)
  $p.StandardInput.BaseStream.Write([BitConverter]::GetBytes([uint32]$png.Length), 0, 4)
  $p.StandardInput.BaseStream.Write($png, 0, $png.Length)
  $p.StandardInput.Close()
  $out = New-Object IO.MemoryStream
  $p.StandardOutput.BaseStream.CopyTo($out)
  [void]$p.WaitForExit(60000)
  $bytes = $out.ToArray()
  if ($bytes.Length -lt 5) { return "(no answer)" }
  "tag $($bytes[0]): " + [Text.Encoding]::UTF8.GetString($bytes, 5, $bytes.Length - 5)
}
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$english = Picture 'Invoice from the orchard 72649183' $false
"PNG english " + [Convert]::ToBase64String($english)
"BEFORE  " + (Read-WithTether $english)
"BEFORE  " + (Read-WithTether (Picture 'Total 48215 due 12/07, ref AB-9034' $false))
Get-WindowsCapability -Online -Name 'Language.OCR*ar-*' | ForEach-Object { [void](Add-WindowsCapability -Online -Name $_.Name) }
$pic = Picture $sentence $true
"PNG arabic " + [Convert]::ToBase64String($pic)
"AFTER   " + (Read-WithTether (Picture 'Total 48215 due 12/07, ref AB-9034' $false))
$ar = Read-WithTether (Picture $sentence $true)
"ARABIC  $ar"
"ARABIC  codes: " + (($ar.ToCharArray() | ForEach-Object { '{0:X4}' -f [int]$_ }) -join ' ')
"ARABIC  found the first word: " + $ar.Contains($word)
"AFTER   " + (Read-WithTether $english)
