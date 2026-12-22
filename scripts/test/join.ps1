param($out,[string[]]$files)
Add-Type -AssemblyName System.Drawing
$im=@($files | % {[Drawing.Image]::FromFile($_)}); [int]$w=0;[int]$h=0; foreach($i in $im){$w+=$i.Width+10;$h=[math]::Max($h,$i.Height)}
$o=New-Object Drawing.Bitmap -ArgumentList $w,$h; $g=[Drawing.Graphics]::FromImage($o);[int]$x=0
foreach($i in $im){$g.DrawImage($i,$x,0,$i.Width,$i.Height);$x+=$i.Width+10;$i.Dispose()}
$o.Save($out)
