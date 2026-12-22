# Draws assets/icon.ico: a glass pill with three dots. Run again only to change the icon.
Add-Type -AssemblyName System.Drawing
function Round($x, $y, $w, $h, $r) {
    $p = New-Object Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90); $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90); $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure(); $p
}
$images = foreach ($n in 16, 24, 32, 48, 64, 256) {
    $b = New-Object Drawing.Bitmap $n, $n
    $g = [Drawing.Graphics]::FromImage($b); $g.SmoothingMode = 'AntiAlias'; $g.ScaleTransform($n / 256, $n / 256)
    $back = New-Object Drawing.Drawing2D.LinearGradientBrush (New-Object Drawing.Point 0, 0), (New-Object Drawing.Point 256, 256), ([Drawing.Color]::FromArgb(90, 170, 255)), ([Drawing.Color]::FromArgb(95, 70, 225))
    $g.FillPath($back, (Round 8 8 240 240 56))
    $pill = Round 34 128 188 76 34
    $g.FillPath((New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(90, 255, 255, 255))), $pill)
    $g.DrawPath((New-Object Drawing.Pen ([Drawing.Color]::FromArgb(220, 255, 255, 255)), 7), $pill)
    foreach ($x in 58, 110, 162) { $g.FillPath([Drawing.Brushes]::White, (Round $x 148 36 36 11)) }
    $m = New-Object IO.MemoryStream; $b.Save($m, [Drawing.Imaging.ImageFormat]::Png)
    [pscustomobject]@{ Size = $n; Bytes = $m.ToArray() }
}
$out = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter $out
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$images.Count)
$at = 6 + 16 * $images.Count
foreach ($i in $images) {
    $w.Write([byte]($i.Size % 256)); $w.Write([byte]($i.Size % 256)); $w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$i.Bytes.Length); $w.Write([uint32]$at); $at += $i.Bytes.Length
}
foreach ($i in $images) { $w.Write($i.Bytes) }
[IO.File]::WriteAllBytes((Join-Path $PSScriptRoot '..\assets\icon.ico'), $out.ToArray())
