# Searching the Start panel for files, folders and programs outside the Start menu, into target\test\find.png, and what memory that
# takes. Launches nothing. Waits until nobody has used the PC for 45 s, and gives up after 9 minutes: the panel needs the focus.
# The bar that was running is started again. -Words: what to search for. -Scale 1.5: as on a screen at 150 %. -Exe: another build.
param([string[]]$Words=@('setup','duong','bao cao','du an'),[double]$Scale=0,[string]$Exe,[string]$Name='find')
. "$PSScriptRoot\lib.ps1"; NeedDev; if(!$Exe){$Exe=$dev}
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
function Memory($when){"{0,-16} private {1}" -f $when,((Get-Process my-taskbar|sort PrivateMemorySize64 -Desc|%{'{0:n1}' -f ($_.PrivateMemorySize64/1MB)}) -join ' + ')}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning
try{
 if($Scale){$env:SIM_SCALE=$Scale.ToString([cultureinfo]::InvariantCulture)}
 StartBar $Exe '--still'; $env:SIM_SCALE=$null; $p=[W]::Panel(); $s=if($Scale){$Scale}else{[W]::Scale()}
 Start-Sleep 14; Memory 'bar alone'; BarClick ((Rect).r-(Rect).l-[int](27*$s)); Start-Sleep 1; "start $(PanelShown)"; Memory 'start open'
 $n=0
 foreach($w in $Words){
  Send $p 0x102 0 0 1; Send $p 0x102 0 0 8
  foreach($c in $w.ToCharArray()){Send $p 0x102 0 0 ([int]$c); Start-Sleep -m 60}
  Start-Sleep -m 500; PanelShot "$out\f$n.png"; $n++
 }
 Memory 'after searches'; Send $p 0x100 0 0 0x1B; Start-Sleep 3; Memory 'closed'
}finally{StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
& "$PSScriptRoot\join.ps1" "$out\$Name.png" (0..($n-1)|%{"$out\f$_.png"}); "see $out\$Name.png"
