# The bar, calendar, control centre and menu at other display scales and on a low screen, into target\test\size-*.png.
# -Only 300: just that one.
param($Only)
. "$PSScriptRoot\lib.ps1"; NeedDev; StopRunning
foreach($c in @('100',1,''),@('125',1.25,''),@('200',2,''),@('300',3,''),@('low',1.75,'1')){
 $name,$k,$low=$c; if($Only -and $Only -ne $name){continue} $env:SIM_SCALE="$k"; $env:SIM_LOW=if($low){$low}else{$null}; StartBar $dev '--still'; $env:SIM_SCALE=$null; $env:SIM_LOW=$null
 $r=Rect; & "$PSScriptRoot\shot.ps1" "$out\bar.png" ($r.l-30*$k) ($r.t-20*$k) ($r.r-$r.l+60*$k) ($r.b-$r.t+20*$k)
 BarClick (47*$k); PanelShot "$out\p1.png"; $a=PanelRect; BarClick (47*$k)
 BarClick (112*$k); PanelShot "$out\p2.png"; $b=PanelRect; BarClick (112*$k)
 BarClick ($r.r-$r.l-4*$k) 0x205; PanelShot "$out\p3.png"; Send ([W]::Panel()) 0x100 0 0 0x1B; Start-Sleep -m 300; StopBar
 "$name  bar $($r.r-$r.l)x$($r.b-$r.t)  calendar top $($a.t)  control centre top $($b.t)"
 & "$PSScriptRoot\join.ps1" "$out\size-$name.png" ('bar','p1','p2','p3'|%{"$out\$_.png"})
}
