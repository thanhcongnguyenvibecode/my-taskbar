# Pictures of everything, into target\test\look.png and strip.png. Uses --still, the only mode that shows in screenshots.
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -Namespace U -Name M -MemberDefinition '[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);'
$was=[Windows.Forms.Cursor]::Position; StopRunning
# a dark maximized window: the strip below it must have its colour
$f=New-Object Windows.Forms.Form; $f.BackColor=[Drawing.Color]::FromArgb(32,33,36); $f.Show(); $f.WindowState='Maximized'; $f.Activate(); 1..10|%{[Windows.Forms.Application]::DoEvents();Start-Sleep -m 60}
StartBar $dev '--still'; [Windows.Forms.Application]::DoEvents()
& "$PSScriptRoot\shot.ps1" "$out\strip.png" 0 1400 2560 200; "strip shown: $(StripOn)"
$r=Rect; foreach($x in 90,91){[void][U.M]::SetCursorPos($r.l+$x,$r.t+33);Start-Sleep -m 500}
& "$PSScriptRoot\shot.ps1" "$out\tip.png" ($r.l-60) 1380 800 220
[void][U.M]::SetCursorPos($was.X,$was.Y); $f.Close(); Start-Sleep -m 500
BarClick 70; "calendar $(PanelShown)"; PanelShot "$out\calendar.png"; BarClick 70
BarClick 168; Start-Sleep 1; "control centre $(PanelShown)"; PanelShot "$out\control.png"; BarClick 168
BarClick ($r.r-$r.l-6) 0x205; "menu $(PanelShown)"; PanelShot "$out\menu.png"; Send ([W]::Panel()) 0x100 0 0 0x1B; Start-Sleep -m 300; StopBar
$env:SIM_PC='1'; StartBar $dev '--still'; $env:SIM_PC=$null
BarClick 168; Start-Sleep 1; PanelShot "$out\pc.png"; BarClick 168; StopBar
& "$PSScriptRoot\join.ps1" "$out\look.png" ('tip','calendar','control','menu','pc'|%{"$out\$_.png"}); "see $out\look.png"
