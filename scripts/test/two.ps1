# Two bars, as with two screens: the right half of the screen plays the main one, the left half another. Takes
# target\test\two.png and two-start.png (Start on the second bar) and prints the memory both need. Needs build-dev.ps1.
# Not the real thing: one screen can be duplicated only once, so the second bar's glass has no picture.
. "$PSScriptRoot\lib.ps1"
NeedDev; StopRunning; StartBar $dev '--still'; Start-Sleep 2; "one bar: $([math]::Round((Get-Process -Id $bar.Id).PrivateMemorySize64/1MB,1)) MB"; StopBar; Start-Sleep 1
 $env:SIM_TWO='1'; StartBar $dev '--still'; $env:SIM_TWO=$null; Start-Sleep 2
$all=@([W]::All('MyTaskbar')|?{([W]::GetWindowLongW($_,-20) -band 0x08080020) -eq 0x08080000 -and [W]::IsWindowVisible($_)})
"bars: $($all.Count)"
foreach($h in $all){$r=New-Object W+R;[void][W]::GetWindowRect($h,[ref]$r);"  x $($r.l)..$($r.r)  y $($r.t)..$($r.b)"}
& "$PSScriptRoot\shot.ps1" "$out\two.png" 0 1340 2560 100
"private: $([math]::Round((Get-Process -Id $bar.Id).PrivateMemorySize64/1MB,1)) MB"
$left=$all|Sort-Object{$r=New-Object W+R;[void][W]::GetWindowRect($_,[ref]$r);$r.l}|Select-Object -First 1
Send $left 0x200 25 20; Send $left 0x202 25 20; Start-Sleep 2
& "$PSScriptRoot\shot.ps1" "$out\two-start.png" 0 600 1280 840
"private with Start open: $([math]::Round((Get-Process -Id $bar.Id).PrivateMemorySize64/1MB,1)) MB"
Send $left 0x202 25 20; Start-Sleep 1
# The menus of the first and the fourth app, with their recent files.
foreach($n in 1,4){$x=27+38*$n; Send $left 0x200 $x 20; Send $left 0x205 $x 20; Start-Sleep 1
 & "$PSScriptRoot\shot.ps1" "$out\two-menu$n.png" 300 900 700 540; Send $left 0x202 330 20; Start-Sleep -m 500; Send $left 0x202 330 20; Start-Sleep -m 500}
"private at the end: $([math]::Round((Get-Process -Id $bar.Id).PrivateMemorySize64/1MB,1)) MB"
"errors: $(Get-Content "$out\err.txt" -Raw)"
StopBar
