# Drags the first picture found for -Word out of the Start panel: into a test program's window, then there by way of its icon on
# the bar, then lets go of one at once. MOVES THE REAL MOUSE for some 10 seconds: waits until nobody has used the PC for 45 s, and
# gives up after 9 minutes. The bar that was running is started again. The picture itself is not changed.
param([string]$Word='logo')
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
Add-Type -Namespace U -Name Q -MemberDefinition '[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern IntPtr WindowFromPoint(System.Drawing.Point p);[DllImport("user32.dll")]public static extern IntPtr GetAncestor(IntPtr h,uint f);[DllImport("user32.dll")]public static extern bool ShowWindowAsync(IntPtr h,int c);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,IntPtr e);' -ReferencedAssemblies System.Drawing
$target="$out\DragTarget.exe"; if(!(Test-Path $target)){& C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe /nologo /target:winexe "/out:$target" "$PSScriptRoot\drag-target.cs"}
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
function Glide($x,$y,$ms){$p=[Windows.Forms.Cursor]::Position;$n=[int]($ms/15);1..$n|%{[void][U.Q]::SetCursorPos($p.X+($x-$p.X)*$_/$n,$p.Y+($y-$p.Y)*$_/$n);Start-Sleep -m 15}}
function Button($f){[U.Q]::mouse_event($f,0,0,0,[IntPtr]::Zero)}
function Log{(Get-Content "$out\args.txt" -Raw)}
# Opens the panel, searches, and puts the mouse on the first picture.
function Find{
 $x=(Rect).r-(Rect).l-[int](27*$s); BarClick $x; $script:p=[W]::Panel()
 foreach($c in $Word.ToCharArray()){Send $p 0x102 0 0 ([int]$c); Start-Sleep -m 60}; Start-Sleep 1
 $r=PanelRect; $edge=(($r.r-$r.l)-736*$s)/2
 $script:px=[int]($r.l+$edge+(32+66)*$s); $script:py=[int]($r.t+$edge+(70+44+45)*$s); Glide $px $py 100
}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning; $was=[Windows.Forms.Cursor]::Position
try{
 StartBar $dev '--still'; $s=[W]::Scale(); $a=Start-Process $target -PassThru; Start-Sleep 12; $a.Refresh(); $ah=$a.MainWindowHandle
 Set-Content "$out\args.txt" '--'
 Find; "panel $(PanelShown)"; Button 2; Start-Sleep -m 60; Glide ($px+20) ($py-10) 100; Start-Sleep -m 300; "still over the panel: panel $(PanelShown)"
 Glide 760 480 500; Start-Sleep -m 300; "outside: panel $(PanelShown)"; & "$PSScriptRoot\shot.ps1" "$out\give.png" 620 340 300 280
 Button 4; Start-Sleep 1; "into the window: $((Log) -match 'dropped inside')"
 Set-Content "$out\args.txt" '--'; [void][U.Q]::ShowWindowAsync($ah,6); Start-Sleep 1
 Find; $r=Rect; $ix=$r.r-[int]($s*(8+78+$(if(Get-CimInstance Win32_Battery){76}else{36})+28+28+13+19)); $iy=$r.t+[int](22*$s)
 Button 2; Start-Sleep -m 60; Glide ($px+20) ($py-10) 100; Glide $ix $iy 500; Glide ($ix+2) $iy 1100
 "came up by resting on its icon: $([U.Q]::GetAncestor([U.Q]::WindowFromPoint((New-Object Drawing.Point 760,480)),2) -eq $ah)"
 Glide 760 480 400; Start-Sleep -m 200; Button 4; Start-Sleep 1; "into the window by way of the icon: $((Log) -match 'dropped inside')"
 # A click that slips a little, and a drag that ends where it began: nothing is dropped or opened by the second.
 Set-Content "$out\args.txt" '--'; Find; Button 2; Glide ($px+30) $py 60; Button 4; Start-Sleep 1; "let go over the panel: panel $(PanelShown), nothing dropped $(!((Log) -match 'dropped'))"
 "bar alive: $(Running)"
}finally{Button 4; [void][U.Q]::SetCursorPos($was.X,$was.Y); Stop-Process -Id $a.Id -EA 0; StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
