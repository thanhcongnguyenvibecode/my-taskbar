# The calendar with its lunar days into target\test\calendar-all.png: this month, a day of it clicked, one of the next month
# clicked, then -Turns of the wheel later (negative: earlier).
# Waits until nobody has used the PC for 45 s, and gives up after 9 minutes. The bar that was running is started again.
param([int[]]$Turns=@(2,-19))
. "$PSScriptRoot\lib.ps1"; NeedDev
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning
try{
 StartBar $dev '--still'; $p=[W]::Panel(); $s=[W]::Scale()
 BarClick ([int](47*$s)); Start-Sleep 1; "calendar $(PanelShown)"; PanelShot "$out\c0.png"
 # The middle of the fourth day in the third row, then the last one in sight, which is in the next month.
 $n=1; foreach($d in @(175,256),@(311,388)){$x,$y=$d|%{($_+22)*$s}; Send $p 0x200 $x $y; Send $p 0x202 $x $y; Start-Sleep -m 700; PanelShot "$out\c$n.png"; $n++}
 # Right, right, down: the ring moves, nothing else is lit.
 foreach($k in 0x27,0x27,0x28){Send $p 0x100 0 0 $k; Start-Sleep -m 100}; Start-Sleep -m 700; PanelShot "$out\c$n.png"; $n++
 foreach($t in $Turns){
  if($t){1..[math]::Abs($t)|%{Send $p 0x20A 0 0 $(if($t -gt 0){-120 -shl 16}else{120 -shl 16})}}
  Start-Sleep -m 700; PanelShot "$out\c$n.png"; $n++
 }
 Get-Process my-taskbar|%{"private {0:n1} MB" -f ($_.PrivateMemorySize64/1MB)}
}finally{StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
& "$PSScriptRoot\join.ps1" "$out\calendar-all.png" (0..($n-1)|%{"$out\c$_.png"}); "see $out\calendar-all.png"
