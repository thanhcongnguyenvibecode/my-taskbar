# Memory and CPU of the RUNNING bar while its panels open again and again: private memory must level off.
. "$PSScriptRoot\lib.ps1"; if(!(Running)){throw 'start the bar first'}
function M($t,$sec=5){
 $all=@(Get-Process my-taskbar); $c=($all|measure CPU -Sum).Sum; Start-Sleep $sec; $all|%{$_.Refresh()}; $c=(($all|measure CPU -Sum).Sum-$c)*100/$sec
 $w=Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "Name like 'my-taskbar%'"
 "{0,-22} cpu {1,5:n1}%  | {2}" -f $t,$c,(($w|sort PrivateBytes -Desc|%{"private {0:n1} ws {1:n1} privWS {2:n1} threads {3}" -f ($_.PrivateBytes/1MB),($_.WorkingSet/1MB),($_.WorkingSetPrivate/1MB),$_.ThreadCount}) -join '  + guard ')
}
function Fast($x){$h=[W]::Input();Send $h 0x200 $x 30;Send $h 0x202 $x 30;Start-Sleep -m 180}
$r=Rect;$w=$r.r-$r.l
foreach($k in 1..3){1..10|%{Fast ($w-70);Fast ($w-70);Fast ($w-168);Fast ($w-168)}; Start-Sleep 1; M "after $($k*20) openings" 2}
BarClick 168; "open $(PanelShown)"; M 'control open' 4; BarClick 168; M 'closed' 6
$s=$w-40; BarClick $s; Start-Sleep 8; "start open $(PanelShown)"; M 'start open' 4; BarClick $s; 1..20|%{Fast $s;Fast $s}; Start-Sleep 1; M 'after 20 starts' 4; BarClick $s; M 'start open again' 4; BarClick $s; M 'closed' 6
