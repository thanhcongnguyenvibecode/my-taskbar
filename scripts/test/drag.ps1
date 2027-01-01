# Real drag and drop of a file onto a test program's icon, then through its icon into its window.
# MOVES THE REAL MOUSE for some seconds: only while nobody is using the PC.
# -Slot: the test program's icon, counted from the right end of the app icons, starting at 0. Here the source window
# and the terminal come after it.
param([int]$Slot=2)
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -Namespace U -Name Q -MemberDefinition '[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern IntPtr WindowFromPoint(System.Drawing.Point p);[DllImport("user32.dll")]public static extern IntPtr GetAncestor(IntPtr h,uint f);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,IntPtr e);' -ReferencedAssemblies System.Drawing
$target="$out\DragTarget.exe"; if(!(Test-Path $target)){& C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe /nologo /target:winexe "/out:$target" "$PSScriptRoot\drag-target.cs"}
Set-Content "$out\args.txt" '--'; Set-Content "$out\dropped file.txt" 'x'
StopRunning; StartBar $dev '--still'
$a=Start-Process $target -PassThru; Start-Sleep 1
$g=Start-Process powershell -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-STA','-WindowStyle','Hidden','-File',"`"$PSScriptRoot\drag-source.ps1`"" -PassThru; Start-Sleep 4; $a.Refresh(); $ah=$a.MainWindowHandle
function Over($x,$y){[U.Q]::GetAncestor([U.Q]::WindowFromPoint((New-Object Drawing.Point $x,$y)),2)}
function Glide($x,$y,$ms){$p=[Windows.Forms.Cursor]::Position;$n=[int]($ms/15);1..$n|%{[void][U.Q]::SetCursorPos($p.X+($x-$p.X)*$_/$n,$p.Y+($y-$p.Y)*$_/$n);Start-Sleep -m 15}}
function Button($f){[U.Q]::mouse_event($f,0,0,0,[IntPtr]::Zero)}
$was=[Windows.Forms.Cursor]::Position; $r=Rect; $iy=$r.t+33
try{
 $ix=$r.r-[int](1.5*(8+78+$(if(Get-CimInstance Win32_Battery){76}else{36})+28+28+13+19+38*$Slot))
 # on the icon first: the source window is still in front then
 Glide 700 400 60; Button 2; Start-Sleep -m 80; Glide 730 420 100; Glide $ix $iy 300; Start-Sleep -m 200
 & "$PSScriptRoot\shot.ps1" "$out\drag.png" ($r.l-60) 1380 1100 220
 Button 4; Start-Sleep 2
 Glide 700 400 60; Button 2; Start-Sleep -m 80; Glide 730 420 100; Glide $ix $iy 300; Glide ($ix+2) $iy 900
 "window came up while dragging: $((Over 760 480) -eq $ah) (slot $Slot, see $out\drag.png)"
 Glide 760 480 400; Button 4; Start-Sleep 1
}finally{Button 4; [void][U.Q]::SetCursorPos($was.X,$was.Y); Stop-Process -Id $a.Id,$g.Id -EA 0; StopBar}
$log=Get-Content "$out\args.txt" -Raw; "dropped inside: $($log -match 'dropped inside')"; "opened by dropping on the icon: $($log -match 'opened with')"
