# A window that fills the screen plays a film, above a maximized one: the mouse at the lower edge calls the bar, and only the
# bar, not the strip. MOVES THE REAL MOUSE for some 15 seconds and covers the screen: waits until nobody has used the PC for 45 s,
# and gives up after 9 minutes. The bar that was running is started again. Picture: target\test\edge.png
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -Namespace U -Name M -MemberDefinition '[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,IntPtr e);[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern IntPtr WindowFromPoint(System.Drawing.Point p);[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetClassNameW(IntPtr h,System.Text.StringBuilder s,int n);' -ReferencedAssemblies System.Drawing
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
function Pump($ms){$t=(Get-Date).AddMilliseconds($ms);while((Get-Date) -lt $t){[Windows.Forms.Application]::DoEvents();Start-Sleep -m 10}}
function To($x,$y){[void][U.M]::SetCursorPos($x,$y)}
# Windows lets a program come to the front only after a real click on it, the bar's panels too.
function Click{[U.M]::mouse_event(2,0,0,0,[IntPtr]::Zero);Pump 50;[U.M]::mouse_event(4,0,0,0,[IntPtr]::Zero)}
function Bar{[W]::IsWindowVisible([W]::Input())}
function Who($h){$c=New-Object Text.StringBuilder 100;[void][U.M]::GetClassNameW($h,$c,100);$o=0;[void][W]::GetWindowThreadProcessId($h,[ref]$o);"$c of $((Get-Process -Id $o -EA 0).ProcessName)$(if($film -and $h -eq $film.Handle){' (film)'})"}
function Shown{([W]::All('MyTaskbar')|?{[W]::IsWindowVisible($_)}|%{$q=New-Object W+R;[void][W]::GetWindowRect($_,[ref]$q);"$([W]::GetWindowLongW($_,-20).ToString('x'))@$($q.l),$($q.t),$($q.r),$($q.b)"}) -join ' '}
function Say($what,$ok){"$(if($ok){'ok  '}else{'FAIL'}) $what"; if(!$ok){$m=[Windows.Forms.Cursor]::Position; "     panel $(PanelShown), bar $(Bar), strip $(StripOn); in front: $(Who ([U.M]::GetForegroundWindow())); mouse $($m.X),$($m.Y) on $(Who ([U.M]::WindowFromPoint($m))); ours: $(Shown)"}}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning; $was=[Windows.Forms.Cursor]::Position
$b=[Windows.Forms.Screen]::PrimaryScreen.Bounds; $mid=[int]($b.Width/2); $low=$b.Height-1
try{
 $page=New-Object Windows.Forms.Form; $page.BackColor='DarkSlateBlue'; $page.Text='Trang'; $page.Show(); $page.WindowState='Maximized'; Pump 500; To $mid 500
 StartBar $dev '--still'; Pump 2500; Say 'before: bar and strip' ((Bar) -and (StripOn))
 $film=New-Object Windows.Forms.Form; $film.FormBorderStyle='None'; $film.StartPosition='Manual'; $film.Bounds=$b; $film.BackColor='Black'; $film.Text='Phim'; $film.TopMost=$true; $film.Show(); To $mid 500; Pump 200; Click; $film.TopMost=$false; Pump 1500
 Say 'the film is in front' ([U.M]::GetForegroundWindow() -eq $film.Handle)
 Say 'film: no bar, no strip' (!(Bar) -and !(StripOn))
 To $mid ($low-40); Pump 900; Say 'on the buttons of the player: no bar' (!(Bar))
 To $mid $low; Pump 60; To $mid ($low-200); Pump 700; Say 'the edge only brushed: no bar' (!(Bar))
 To 60 $low; Pump 900; Say 'the edge far from the bar: no bar' (!(Bar))
 $t=Get-Date; To $mid $low; while(!(Bar) -and ((Get-Date)-$t).TotalSeconds -lt 3){Pump 10}; $ms=[int]((Get-Date)-$t).TotalMilliseconds; Say "the edge: bar after $ms ms" (Bar); Pump 700
 Say 'and no strip' (!(StripOn)); $r=Rect; & "$PSScriptRoot\shot.ps1" "$out\edge.png" ($r.l-300) ($b.Height-170) ($r.r-$r.l+600) 170
 To ($r.l+100) ($r.t+15); Pump 1200; Say 'stays under the mouse' (Bar)
 $t=Get-Date; To $mid 500; while((Bar) -and ((Get-Date)-$t).TotalSeconds -lt 3){Pump 10}; Say "mouse away: gone after $([int]((Get-Date)-$t).TotalMilliseconds) ms" (!(Bar)); Pump 500
 To $mid $low; Pump 900; $r=Rect; To ($r.r-[int](85*[W]::Scale())) ($low-20); Pump 300; Click; Pump 900; # hovered, the bar's window is 38 dip wider on each side
 Say 'its calendar opens over the film, no strip' ((PanelShown) -and (Bar) -and !(StripOn))
 To $mid 500; Pump 1200; Say 'and stays while it is open' ((PanelShown) -and (Bar)); Click; Pump 1500; Say 'back to the film: all gone' (!(PanelShown) -and !(Bar))
 $film.Cursor=New-Object Windows.Forms.Cursor ([Windows.Forms.Cursor]::Current.CopyHandle()); [Windows.Forms.Cursor]::Hide(); Pump 200; To $mid $low; Pump 1200; Say 'a game that hides the mouse: no bar' (!(Bar)); [Windows.Forms.Cursor]::Show(); To $mid 500; Pump 300
 [Windows.Forms.Cursor]::Clip=New-Object Drawing.Rectangle 0,0,($b.Width-1),($b.Height); To $mid $low; Pump 1200; Say 'a game that locks it in: no bar' (!(Bar)); [Windows.Forms.Cursor]::Clip=[Drawing.Rectangle]::Empty; To $mid 500; Pump 300
 $film.Close(); Pump 1500; Say 'film over: bar and strip' ((Bar) -and (StripOn)); Say 'bar alive' (Running)
}finally{[Windows.Forms.Cursor]::Clip=[Drawing.Rectangle]::Empty; if($film){$film.Dispose()}; $page.Dispose(); To $was.X $was.Y; StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
