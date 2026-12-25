# The Start panel into target\test\start.png: first opening, scrolled, a search selected with Ctrl+A, a group, the menus of an app and of power.
# Launches nothing. It closes when another window takes the focus, so leave the PC alone meanwhile.
. "$PSScriptRoot\lib.ps1"; NeedDev; StopRunning
function TypeText($t){foreach($c in $t.ToCharArray()){Send ([W]::Panel()) 0x102 0 0 ([int]$c)};Start-Sleep -m 300}
function At($x,$y,$m=0x202){$p=[W]::Panel();$x=($x+22)*1.5;$y=($y+22)*1.5;Send $p 0x200 $x $y;Start-Sleep -m 60;Send $p $m $x $y;Start-Sleep -m 700}
function Open{$r=Rect;BarClick ($r.r-$r.l-40)}
StartBar $dev '--still'; $p=[W]::Panel()
Open; "start $(PanelShown)"; Start-Sleep 7; PanelShot "$out\s0.png"
1..5|%{Send $p 0x20A 0 0 (-120 -shl 16)}; Start-Sleep -m 500; PanelShot "$out\s1.png"
TypeText 'python'; TypeText ([string][char]1); PanelShot "$out\s2.png"; TypeText ([string][char]8); 1..40|%{Send $p 0x20A 0 0 (-120 -shl 16)}; Start-Sleep -m 500; PanelShot "$out\s3.png"
Send $p 0x100 0 0 0x1B; Start-Sleep -m 400; Open; At 74 160 0x205; "app menu $(PanelShown)"; PanelShot "$out\s4.png"; 1..2|%{Send $p 0x100 0 0 0x1B; Start-Sleep -m 400} # the menu, then the panel
Open; At 682 641; "power menu $(PanelShown)"; PanelShot "$out\s5.png"; 1..2|%{Send $p 0x100 0 0 0x1B; Start-Sleep -m 300}; StopBar
& "$PSScriptRoot\join.ps1" "$out\start.png" (0..5|%{"$out\s$_.png"}); "see $out\start.png"
