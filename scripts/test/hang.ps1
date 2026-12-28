# The bar hangs for good (only the test build can be told to): the Windows taskbar has to come back by itself, the place where it
# hung has to be written down, and "Mở lại" has to bring the bar back. Before that a minute without a false alarm.
# Waits until nobody has used the PC for 45 s, gives up after 9 minutes. The bar that was running is started again.
param([int]$Quiet=60)
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -Namespace U -Name H -MemberDefinition '[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindowW(string c,string t);[DllImport("user32.dll")]public static extern IntPtr GetWindow(IntPtr h,uint c);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll")]public static extern int GetWindowLongW(IntPtr h,int i);[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);'
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning
$dump="$env:APPDATA\my-taskbar\hang.dmp"; $keep="$dump.keep"; if(Test-Path $dump){Move-Item $dump $keep -Force}
function Windows{[bool]((Trays) -match 'explorer visible=True')}
function Dialog{[U.H]::FindWindowW('#32770','My Taskbar')}
# No picture of it: whatever else is open would be in there.
function Seen($h){
 if($h -eq [IntPtr]::Zero -or ![U.H]::IsWindowVisible($h)){return $false}
 for($a=[U.H]::GetWindow($h,3);$a -ne [IntPtr]::Zero;$a=[U.H]::GetWindow($a,3)){if([U.H]::IsWindowVisible($a) -and !([U.H]::GetWindowLongW($a,-20) -band 8)){return $false}}; $true
}
function Hang($answer){
 $id=(Get-Process my-taskbar|sort PrivateMemorySize64 -Desc|select -First 1).Id
 Send ([W]::Input()) (0x8000+98) 0 0; $t=[Diagnostics.Stopwatch]::StartNew()
 while(!(Windows) -and $t.Elapsed.TotalSeconds -lt 40){Start-Sleep -m 100}
 "hung: Windows taskbar back $(Windows) after $([math]::Round($t.Elapsed.TotalSeconds,1)) s, bar ended $(!(Get-Process -Id $id -EA 0))"
 Start-Sleep 1; $d=Dialog; "asked $($d -ne [IntPtr]::Zero), seen $(Seen $d)"
 [void][U.H]::PostMessageW($d,0x111,[IntPtr]$answer,[IntPtr]::Zero); Start-Sleep 6
}
try{
 StartBar $dev; "started: Windows taskbar hidden $(!(Windows))"
 BarClick ([int](47*[W]::Scale())); Start-Sleep $Quiet; "after $Quiet s: still running $(Running), hidden $(!(Windows)), dump written $(Test-Path $dump)"
 Get-Process my-taskbar|%{"private {0:n1} MB, cpu {1:n2} s" -f ($_.PrivateMemorySize64/1MB),$_.CPU}
 Hang 6; "after yes: bar back $(Running), Windows taskbar hidden $(!(Windows))"
 "dump: $(if(Test-Path $dump){"$([math]::Round((Get-Item $dump).Length/1KB)) KB"}else{'none'})"; Copy-Item $dump "$out\hang.dmp" -Force -EA 0
 Hang 7; "after no: bar running $(Running), Windows taskbar there $(Windows)"
}finally{
 Remove-Item $dump -EA 0; if(Test-Path $keep){Move-Item $keep $dump -Force}
 StopRunning; if($before){explorer.exe $before}
}
