# The panel with the tray icons that are not on the bar, into target\test\tray.png: the user's own, nine of ours, four of
# ours. Clicks go only to ours, and what arrives is printed. Waits until nobody has used the PC for 45 s, and gives up after
# 9 minutes. The bar that was running is started again.
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning
function Pump($ms){$t=(Get-Date).AddMilliseconds($ms);while((Get-Date) -lt $t){[Windows.Forms.Application]::DoEvents();Start-Sleep -m 15}}
# The middle of cell $i, for the panel's window.
function Cell($i){(31+42*($i%5)+22)*$s;(31+42*[math]::Floor($i/5)+22)*$s}
$heard=New-Object Collections.ArrayList; $icons=@()
try{
 StartBar $dev '--still'; $s=[W]::Scale(); $w=(Rect); $wide=$w.r-$w.l
 # Right of the arrow: one icon, the control centre, the clock.
 BarClick ([int](180*$s)); Start-Sleep 1; $p=[W]::Panel(); $w=(Rect)
 "own icons: panel $(PanelShown), bar as wide as before: $(($w.r-$w.l) -eq $wide)"; PanelShot "$out\t0.png"
 BarClick ([int](180*$s)); "again: panel $(PanelShown)"; StopBar; Start-Sleep 1
 $env:SIM_TRAY='Thu '; StartBar $dev '--still'; $env:SIM_TRAY=$null
 $pictures='Information','Warning','Error','Question','Shield'
 $icons=1..9|%{$i=New-Object Windows.Forms.NotifyIcon; $i.Icon=New-Object Drawing.Icon ([Drawing.SystemIcons]::($pictures[$_%5])),16,16; if($_%2){$i.Icon=[Drawing.SystemIcons]::($pictures[$_%5])}; $i.Text="Thu $_"; $i.Visible=$true
  $i.add_MouseClick({param($o,$e)[void]$heard.Add("$($o.Text) $($e.Button)")}); $i.add_MouseDoubleClick({param($o,$e)[void]$heard.Add("$($o.Text) double")}); $i}
 $menu=New-Object Windows.Forms.ContextMenuStrip; [void]$menu.Items.Add('Muc thu'); $icons[8].ContextMenuStrip=$menu; Pump 1500
 BarClick ([int](152*$s)); Pump 800; $p=[W]::Panel()
 $x,$y=Cell 6; "nine of ours: panel $(PanelShown)"
 # By key: the real mouse is elsewhere, so a posted move is taken back at once.
 Send $p 0x100 0 0 0x27; Send $p 0x100 0 0 0x28; Pump 500; PanelShot "$out\t1.png"; Send $p 0x100 0 0 0x0D; Pump 400; "right, down, Enter (6): $($heard -join ', ')"; $heard.Clear()
 Send $p 0x201 $x $y; Send $p 0x202 $x $y; Pump 400; "left on 7: $($heard -join ', '); panel $(PanelShown)"; $heard.Clear()
 $x,$y=Cell 2; Send $p 0x201 $x $y; Send $p 0x202 $x $y; Send $p 0x203 $x $y; Send $p 0x202 $x $y; Pump 400; "double on 3: $($heard -join ', ')"; $heard.Clear()
 $icons[3..7]|%{$_.Visible=$false}; Pump 1200; "four left: panel $(PanelShown)"; PanelShot "$out\t2.png"
 $x,$y=Cell 3; Send $p 0x204 $x $y; Send $p 0x205 $x $y; Pump 800; "right on 9: $($heard -join ', '); its menu $($menu.Visible), panel $(PanelShown)"; $menu.Close(); Pump 200
 Get-Process my-taskbar|%{"private {0:n1} MB" -f ($_.PrivateMemorySize64/1MB)}
}finally{$icons|%{$_.Visible=$false;$_.Dispose()}; StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
& "$PSScriptRoot\join.ps1" "$out\tray.png" (0..2|%{"$out\t$_.png"}); "see $out\tray.png"
