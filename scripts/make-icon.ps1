# LowMonitor uygulama simgesi (ADR-0050, ADR-0086): koyu zemin üzerinde tepsi simgesinin bölmeli çubukları.
# Solda CPU (beyaz), sağda ortadan yarık RAM (turuncu), ortada AI moru. Çıktı: assets\lowmonitor.ico (PNG girdili).
# Kullanım (repo kökünden): powershell -NoProfile -File scripts\make-icon.ps1 [-Preview]
param([switch]$Preview)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

function Get-Color([string]$hex) { [System.Drawing.ColorTranslator]::FromHtml($hex) }
$bg     = Get-Color '#1C1C1C'                                     # arayüz yüzeyi
$track  = [System.Drawing.Color]::FromArgb(56, 0xF4, 0xF4, 0xF4)  # boş bölme
$white  = Get-Color '#F4F4F4'
$orange = Get-Color '#FF8A1F'
$violet = Get-Color '#C77DFF'
$sizes  = 16, 20, 24, 32, 40, 48, 64, 256

function Add-Rect($g, $color, $x, $y, $w, $h) {
    if ($w -le 0 -or $h -le 0) { return }
    $brush = New-Object System.Drawing.SolidBrush $color
    $g.FillRectangle($brush, [int]$x, [int]$y, [int]$w, [int]$h)
    $brush.Dispose()
}

function New-IconPng([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    # Zemin: yuvarlak köşe (kenar yumuşatmalı); bölmeler piksel hizalı (küçük boyutta keskin kalsın)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $r = [Math]::Max(2, [Math]::Round($s * 0.2)); $d = 2 * $r
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $p.AddArc(0, 0, $d, $d, 180, 90); $p.AddArc($s - $d - 1, 0, $d, $d, 270, 90)
    $p.AddArc($s - $d - 1, $s - $d - 1, $d, $d, 0, 90); $p.AddArc(0, $s - $d - 1, $d, $d, 90, 90)
    $p.CloseFigure()
    $g.FillPath((New-Object System.Drawing.SolidBrush $bg), $p)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::None

    $pad = if ($s -le 24) { 2 } else { [Math]::Round($s * 0.15) }
    $c = $s - 2 * $pad
    $gap = [Math]::Max(1, [Math]::Round($c / 16))
    $cellH = [Math]::Floor(($c - 3 * $gap) / 4)
    $height = 4 * $cellH + 3 * $gap
    $top = [Math]::Floor(($s - $height) / 2)
    $barW = [Math]::Floor($c * 6 / 16)
    $left = $pad; $right = $s - $pad - $barW
    $slit = [Math]::Max(1, [Math]::Round($barW / 3))
    $half = [Math]::Floor(($barW - $slit) / 2)

    # Doluluk (bölme sayısı): CPU 2,4 · RAM 3,3
    foreach ($bar in @(@($left, 2.4, $white, $false), @($right, 3.3, $orange, $true))) {
        $x = $bar[0]
        # [x, genişlik] listesi; RAM iki parça (yarık)
        $parts = New-Object System.Collections.ArrayList
        if ($bar[3]) {
            [void]$parts.Add(@($x, $half)); [void]$parts.Add(@(($x + $barW - $half), $half))
        }
        else { [void]$parts.Add(@($x, $barW)) }
        for ($k = 0; $k -lt 4; $k++) {
            $y = $top + $height - ($k + 1) * $cellH - $k * $gap
            $f = [Math]::Min(1.0, [Math]::Max(0.0, $bar[1] - $k))
            $fh = [Math]::Round($cellH * $f)
            foreach ($part in $parts) {
                Add-Rect $g $track $part[0] $y $part[1] ($cellH - $fh)
                Add-Rect $g $bar[2] $part[0] ($y + $cellH - $fh) $part[1] $fh
            }
        }
    }
    # AI çizgisi (16 px'te boşluk dar kalır: yalnız 20 px ve üstü)
    $mid = $right - ($left + $barW)
    if ($s -ge 20) {
        $lw = [Math]::Max(1, [Math]::Round($mid / 3))
        if (($mid - $lw) % 2) { $lw++ }
        Add-Rect $g $violet ($left + $barW + ($mid - $lw) / 2) $top $lw $height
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
    $prev.Save((Join-Path $root 'target\icon-preview.png'), [System.Drawing.Imaging.ImageFormat]::Png)
    Write-Host (Join-Path $root 'target\icon-preview.png')
}
