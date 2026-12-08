# LowMonitor uygulama simgesi (ADR-0050): koyu zemin üzerinde tray simgesinin çift çubuğu.
# Sol çubuk beyaz (daha boş), sağ çubuk turuncu (daha dolu), gri iz. Çıktı: assets\lowmonitor.ico (PNG girdili).
# Kullanım (repo kökünden): powershell -NoProfile -File scripts\make-icon.ps1 [-Preview]
param([switch]$Preview)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$bg     = [System.Drawing.ColorTranslator]::FromHtml('#1C1C1C')   # arayüz yüzeyi
$track  = [System.Drawing.Color]::FromArgb(97, 0x8A, 0x8A, 0x8A)  # soluk, %38 (tray izi)
$white  = [System.Drawing.ColorTranslator]::FromHtml('#E6E6E6')   # arayüz metni / tray normal
$orange = [System.Drawing.ColorTranslator]::FromHtml('#F0A030')   # tray uyarı
$sizes  = 16, 20, 24, 32, 40, 48, 64, 256

function New-IconPng([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    # Zemin: yuvarlak köşe (kenar yumuşatmalı); çubuklar piksel hizalı (küçük boyutta keskin kalsın)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $r = [Math]::Max(2, [Math]::Round($s * 0.2)); $d = 2 * $r
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $p.AddArc(0, 0, $d, $d, 180, 90); $p.AddArc($s - $d - 1, 0, $d, $d, 270, 90)
    $p.AddArc($s - $d - 1, $s - $d - 1, $d, $d, 0, 90); $p.AddArc(0, $s - $d - 1, $d, $d, 90, 90)
    $p.CloseFigure()
    $g.FillPath((New-Object System.Drawing.SolidBrush $bg), $p)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::None
    $w = [Math]::Max(2, [Math]::Round($s * 0.25)); $gap = [Math]::Max(1, [Math]::Round($s * 0.10))
    $x0 = [Math]::Floor(($s - (2 * $w + $gap)) / 2)
    $top = [Math]::Round($s * 0.15); $h = $s - 2 * $top
    foreach ($bar in @(@($x0, 0.45, $white), @(($x0 + $w + $gap), 0.80, $orange))) {
        $x = $bar[0]; $fill = [Math]::Max(1, [Math]::Round($h * $bar[1]))
        $g.FillRectangle((New-Object System.Drawing.SolidBrush $track), $x, $top, $w, $h)
        $g.FillRectangle((New-Object System.Drawing.SolidBrush $bar[2]), $x, $top + $h - $fill, $w, $fill)
    }
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}

$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'assets'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$pngs = foreach ($s in $sizes) { , (New-IconPng $s) }

# ICO: 6 bayt başlık + 16 baytlık girdiler + PNG verileri (Vista+ her boyutta PNG kabul eder)
$out = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter $out
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $len = $pngs[$i].Length
    $dim = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([byte]$dim); $bw.Write([byte]$dim); $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32); $bw.Write([uint32]$len); $bw.Write([uint32]$offset)
    $offset += $len
}
foreach ($png in $pngs) { $bw.Write($png) }
$bw.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $dir 'lowmonitor.ico'), $out.ToArray())
Write-Host "assets\lowmonitor.ico: $($sizes -join ', ') px, $($out.Length) bayt"

if ($Preview) {
    # Önizleme: tüm boyutlar 4x büyütülmüş, yan yana (git dışı)
    $prev = New-Object System.Drawing.Bitmap 1400, 300
    $g = [System.Drawing.Graphics]::FromImage($prev); $g.Clear([System.Drawing.Color]::FromArgb(255, 245, 245, 245))
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::NearestNeighbor
    $x = 10
    for ($i = 0; $i -lt $sizes.Count - 1; $i++) {
        $img = [System.Drawing.Image]::FromStream((New-Object System.IO.MemoryStream (, $pngs[$i])))
        $z = [Math]::Min(4, [Math]::Floor(256 / $sizes[$i])); $g.DrawImage($img, $x, 10, $sizes[$i] * $z, $sizes[$i] * $z)
        $x += $sizes[$i] * $z + 12
    }
    $prev.Save((Join-Path $env:TEMP 'lowmonitor-icon-preview.png'), [System.Drawing.Imaging.ImageFormat]::Png)
    Write-Host (Join-Path $env:TEMP 'lowmonitor-icon-preview.png')
}
