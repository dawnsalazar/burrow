# Builds assets\burrow.ico (the exe's icon) from assets\icon.html.
# Renders the bunny with Edge at 256 px on a transparent background, then packs high-quality
# downscales at every size Windows uses into one .ico (PNG-compressed entries).
Set-Location $PSScriptRoot
Add-Type -AssemblyName System.Drawing

$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
$big = Join-Path $PSScriptRoot 'icon-256.png'
$page = 'file:///' + (Join-Path $PSScriptRoot 'icon.html').Replace('\', '/')
& $edge --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --window-size=256,256 `
    --default-background-color=00000000 --virtual-time-budget=2000 "--user-data-dir=$env:TEMP\burrow-icon-render" `
    "--screenshot=$big" $page 2>$null
Start-Sleep 2

$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$source = [Drawing.Bitmap]::FromFile($big)
$images = foreach ($s in $sizes) {
    $bmp = New-Object Drawing.Bitmap $s, $s, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([Drawing.Color]::Transparent)
    $g.DrawImage($source, 0, 0, $s, $s)
    $ms = New-Object IO.MemoryStream
    $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    , $ms.ToArray()
}
$source.Dispose()

$out = New-Object IO.MemoryStream
$w = New-Object IO.BinaryWriter $out
$w.Write([UInt16]0); $w.Write([UInt16]1); $w.Write([UInt16]$sizes.Count)   # ICONDIR
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {                                  # ICONDIRENTRY
    $s = $sizes[$i]; $len = $images[$i].Length
    $w.Write([byte]($s % 256)); $w.Write([byte]($s % 256))                 # 256 is stored as 0
    $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([UInt16]1); $w.Write([UInt16]32)
    $w.Write([UInt32]$len); $w.Write([UInt32]$offset)
    $offset += $len
}
foreach ($img in $images) { $w.Write($img) }
$w.Flush()
[IO.File]::WriteAllBytes((Join-Path $PSScriptRoot 'burrow.ico'), $out.ToArray())
"burrow.ico: {0:N0} bytes, sizes {1}" -f $out.Length, ($sizes -join ', ')
