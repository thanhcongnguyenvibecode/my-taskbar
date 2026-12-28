# Is it smooth, and what does it cost? Memory, CPU at rest and with something moving behind the bar, then the time between frames
# while the Start panel scrolls and the calendar turns over that. Waits until nobody has used the PC for 45 s, gives up after
# 9 minutes. The bar that was running is started again. -Exe: another build made by build-dev.ps1.
param([string]$Exe,[string]$Name='new')
. "$PSScriptRoot\lib.ps1"; NeedDev; if(!$Exe){$Exe=$dev}
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning
function Memory{((Get-Process my-taskbar|sort PrivateMemorySize64 -Desc|%{'{0:n1}' -f ($_.PrivateMemorySize64/1MB)}) -join ' + ')}
function Cpu($sec){$a=Get-Process my-taskbar;$c=($a|measure CPU -Sum).Sum;Start-Sleep $sec;$a|%{$_.Refresh()};'{0:n2}%' -f (100*(($a|measure CPU -Sum).Sum-$c)/$sec)}
$film="$out\film.ps1"
@'
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing 'using System;using System.Drawing;using System.Windows.Forms;public class Film:Form{int n;[System.Runtime.InteropServices.DllImport("user32.dll")]static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int g,uint f);protected override bool ShowWithoutActivation{get{return true;}}public Film(){DoubleBuffered=true;FormBorderStyle=FormBorderStyle.None;StartPosition=FormStartPosition.Manual;var b=Screen.PrimaryScreen.Bounds;Bounds=new Rectangle(b.Width/4,b.Height/3,b.Width/2,b.Height*2/3);var t=new Timer{Interval=15};t.Tick+=(s,e)=>{if(n==0)SetWindowPos(Handle,IntPtr.Zero,0,0,0,0,0x53);n+=6;Invalidate();};t.Start();}protected override void OnPaint(PaintEventArgs e){for(int i=-1;i<Width/80+1;i++)e.Graphics.FillRectangle(i%2==0?Brushes.SteelBlue:Brushes.DarkOrange,i*80+n%160,0,80,Height);}}'
[Windows.Forms.Application]::Run((New-Object Film))
'@ | Set-Content -Encoding utf8 $film
$movie=$null
try{
 $env:FRAMES="$out\frames-$Name.txt"; Remove-Item $env:FRAMES -EA 0; StartBar $Exe; $env:FRAMES=$null; $p=[W]::Panel(); $s=[W]::Scale()
 Start-Sleep 14; "$Name  memory at rest $(Memory)   cpu $(Cpu 30)"
 $movie=Start-Process powershell -ArgumentList '-NoProfile','-WindowStyle','Hidden','-ExecutionPolicy','Bypass','-File',"`"$film`"" -PassThru -WindowStyle Hidden
 Start-Sleep 5; & "$PSScriptRoot\shot.ps1" "$out\film-$Name.png" 0 0 2560 1440; "$Name  moving behind the bar   cpu $(Cpu 10)"
 BarClick ((Rect).r-(Rect).l-[int](27*$s)); "start $(PanelShown)"
 foreach($k in 1..60){Send $p 0x20A 0 0 $(if($k%20 -lt 10){-120 -shl 16}else{120 -shl 16});Start-Sleep -m 110}
 & "$PSScriptRoot\shot.ps1" "$out\film2-$Name.png" 0 0 2560 1440; "$Name  start open, moving   memory $(Memory)"; Send $p 0x100 0 0 0x1B; Start-Sleep -m 500
 BarClick ([int](47*$s)); "calendar $(PanelShown)"; foreach($k in 1..30){Send $p 0x20A 0 0 (-120 -shl 16);Start-Sleep -m 230}
 Send $p 0x100 0 0 0x1B; Start-Sleep 2; "$Name  closed   memory $(Memory)"
}finally{if($movie){Stop-Process -Id $movie.Id -Force -EA 0}; StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
$lines=Get-Content "$out\frames-$Name.txt"; $all=$lines|select -Skip 1|%{$g,$w=$_ -split ' ';[pscustomobject]@{g=$g/1000;w=$w/1000}}
$gaps=@($all.g|?{$_ -gt 0 -and $_ -lt 1000}|sort); $work=@($all.w|sort)
function At($a,$q){'{0:n1}' -f $a[[int](($a.Count-1)*$q)]}
"$Name  $($lines[0])  frames $($all.Count)   apart ms: median $(At $gaps .5)  95% $(At $gaps .95)  99% $(At $gaps .99)   over 25 ms: $(@($gaps|?{$_ -gt 25}).Count)  over 40 ms: $(@($gaps|?{$_ -gt 40}).Count)  worst $(At $gaps 1)   drawing ms: median $(At $work .5)  99% $(At $work .99)  worst $(At $work 1)"
