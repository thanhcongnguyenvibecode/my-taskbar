# Searching the Start panel for programs outside the Start menu (from the index of Windows Search), into target\test\find.png.
# Launches nothing. Waits until nobody has used the PC for 45 s, and gives up after 9 minutes: the panel needs the focus.
# The bar that was running is started again. -Words: what to search for.
param([string[]]$Words=@('setup','edge','lk magic'))
. "$PSScriptRoot\lib.ps1"; NeedDev
$idle={[int64](& "$PSScriptRoot\idle.ps1")}; $until=(Get-Date).AddMinutes(9)
while((& $idle) -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path
StopRunning
try{
 StartBar $dev '--still'; $p=[W]::Panel(); $s=[W]::Scale()
 Start-Sleep 8; Send ([W]::Input()) 0x200 ([int](27*$s)) 30; BarClick ((Rect).r-(Rect).l-[int](27*$s)); "start $(PanelShown)"
 $n=0
 foreach($w in $Words){
  Send $p 0x102 0 0 1; Send $p 0x102 0 0 8
  foreach($c in $w.ToCharArray()){Send $p 0x102 0 0 ([int]$c)}
  Start-Sleep -m 400; PanelShot "$out\f$n.png"; "$w $(PanelShown)"; $n++
 }
 Get-Process my-taskbar|%{"private {0:n1} MB" -f ($_.PrivateMemorySize64/1MB)}
 Send $p 0x100 0 0 0x1B; Start-Sleep -m 400
}finally{StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
& "$PSScriptRoot\join.ps1" "$out\find.png" (0..($n-1)|%{"$out\f$_.png"}); "see $out\find.png"
