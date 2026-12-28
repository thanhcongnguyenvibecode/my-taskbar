# The calendar with its lunar days into target\test\calendar-all.png: this month, then -Turns of the wheel later (negative: earlier).
# Waits until nobody has used the PC for 45 s, and gives up after 9 minutes. The bar that was running is started again.
param([int[]]$Turns=@(2,-19))
. "$PSScriptRoot\lib.ps1"; NeedDev
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning
try{
 StartBar $dev '--still'; $p=[W]::Panel(); $s=[W]::Scale()
 BarClick ([int](47*$s)); Start-Sleep 1; "calendar $(PanelShown)"; PanelShot "$out\c0.png"; $n=1
 foreach($t in $Turns){
  if($t){1..[math]::Abs($t)|%{Send $p 0x20A 0 0 $(if($t -gt 0){-120 -shl 16}else{120 -shl 16})}}
  Start-Sleep -m 700; PanelShot "$out\c$n.png"; $n++
 }
 Get-Process my-taskbar|%{"private {0:n1} MB" -f ($_.PrivateMemorySize64/1MB)}
}finally{StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
& "$PSScriptRoot\join.ps1" "$out\calendar-all.png" (0..($n-1)|%{"$out\c$_.png"}); "see $out\calendar-all.png"
