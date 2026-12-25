# Pushes the bar's windows below all others and sees whether it brings them back. Started by Explorer, as for the user:
# Windows ignores some requests of a program started that way, and not those of one started from here.
param([string]$Exe="$PSScriptRoot\..\..\target\release\my-taskbar.exe",[int]$Runs=3)
. "$PSScriptRoot\lib.ps1"
Add-Type 'using System;using System.Runtime.InteropServices;public class Z{[DllImport("user32.dll")]static extern IntPtr GetWindow(IntPtr h,uint c);[DllImport("user32.dll")]static extern int GetWindowLong(IntPtr h,int i);[DllImport("user32.dll")]static extern bool IsWindowVisible(IntPtr h);
public static int Over(IntPtr v){int n=0;for(var h=GetWindow(v,3);h!=IntPtr.Zero;h=GetWindow(h,3))if(IsWindowVisible(h)&&(GetWindowLong(h,-20)&8)==0)n++;return n;}}'
$Exe=(Resolve-Path $Exe).Path
function View{$i=Rect;[W]::All('MyTaskbar')|?{$r=New-Object W+R;[void][W]::GetWindowRect($_,[ref]$r);$e=[W]::GetWindowLongW($_,-20);($e -band 0x20) -and ($e -band 8) -and [W]::IsWindowVisible($_) -and $r.l -lt $i.l -and $r.r -gt $i.r -and $r.b -eq $i.b -and $r.t -gt 0}|select -First 1}
function Sink($h){[void][N]::SetWindowPos($h,[IntPtr]1,0,0,0,0,0x13)}
function Await($what){$t=[Diagnostics.Stopwatch]::StartNew();while(([Z]::Over($v)+[Z]::Over($in)) -and $t.ElapsedMilliseconds -lt 1500){Start-Sleep -m 10};$ok=!([Z]::Over($v)+[Z]::Over($in));"$(if($ok){'ok  '}else{'FAIL'}) $what, $($t.ElapsedMilliseconds) ms"}
foreach($run in 1..$Runs){
 StopBar;for($k=0;$k -lt 40 -and (Running);$k++){Start-Sleep -m 250}
 explorer.exe $Exe;Start-Sleep 5
 $in=[W]::Input();$v=View
 # The timer that looks at the windows again; then the mouse coming onto the bar.
 foreach($k in 1..3){Sink $v;Sink $in;[void][W]::PostMessageW($in,0x113,[IntPtr]3,[IntPtr]0);Await "run $run, timer $k"}
 foreach($k in 1..3){Send $in 0x2A3 0 0;Start-Sleep -m 200;Sink $v;Send $in 0x200 60 25;Await "run $run, mouse $k"}
}
