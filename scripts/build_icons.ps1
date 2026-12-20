Add-Type -AssemblyName System.Drawing
$root = Split-Path -Parent $PSScriptRoot
$src = Join-Path $root 'assets\icon-source.png'
$out = Join-Path $root 'src-tauri\icons'
$tmp = Join-Path $out '_ico_sizes'
New-Item -ItemType Directory -Force $out | Out-Null
if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
New-Item -ItemType Directory -Force $tmp | Out-Null

$source = [System.Drawing.Bitmap]::FromFile($src)
function Save-Resized([int]$size, [string]$path) {
  $bmp = New-Object System.Drawing.Bitmap $size, $size
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.Clear([System.Drawing.Color]::Transparent)
  $g.CompositingMode = [System.Drawing.Drawing2D.CompositingMode]::SourceCopy
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
  $g.DrawImage($source, 0, 0, $size, $size)
  $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
}

foreach ($s in 256, 128, 64, 48, 32, 24, 16) {
  Save-Resized $s (Join-Path $tmp ("{0}.png" -f $s))
}
Copy-Item (Join-Path $tmp '256.png') (Join-Path $out 'icon.png') -Force
Copy-Item (Join-Path $tmp '256.png') (Join-Path $out '128x128@2x.png') -Force
Copy-Item (Join-Path $tmp '128.png') (Join-Path $out '128x128.png') -Force
Copy-Item (Join-Path $tmp '32.png') (Join-Path $out '32x32.png') -Force
$source.Dispose()
Write-Output "PNG sizes written to $out"
