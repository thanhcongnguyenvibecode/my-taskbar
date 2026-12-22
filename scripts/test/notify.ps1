# Notifications: Windows' own, one an app draws itself (an Edge window stands in for Zalo's), and the bar being killed.
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type -Namespace U -Name T -MemberDefinition '[DllImport("user32.dll")]public static extern bool ShowWindow(IntPtr h,int c);[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern int GetWindowText(IntPtr h,System.Text.StringBuilder b,int n);'
function Title($h){$b=New-Object Text.StringBuilder 200;[void][U.T]::GetWindowText($h,$b,200);"$b"}
function Wait($ms){$s=[Diagnostics.Stopwatch]::StartNew();while(!(Banner) -and $s.ElapsedMilliseconds -lt $ms){Start-Sleep -m 20};"banner $([bool](Banner)) after $($s.ElapsedMilliseconds) ms"}
StopRunning; StartBar $dev '--still'
& "$PSScriptRoot\toast.ps1"; "Windows: $(Wait 5000)"; Start-Sleep -m 600; & "$PSScriptRoot\shot.ps1" "$out\n1.png" 1900 1200 660 400
$b=Banner; if($b){$x=[int](1.5*(22+364-22));$y=[int](1.5*42);Send $b 0x200 $x $y;Send $b 0x202 $x $y;Start-Sleep 1;"closed with X: $(!(Banner))"}
$dir="$out\edge"
Start-Process "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe" -ArgumentList "--user-data-dir=`"$dir`"",'--no-first-run','--window-size=560,190','--window-position=300,300',"--app=file:///$($PSScriptRoot -replace '\\','/' -replace ' ','%20')/popup.html"
Start-Sleep 4; $w=[W]::All('Chrome_WidgetWin_1')|?{(Title $_) -eq 'Zalo' -and [W]::IsWindowVisible($_)}|select -First 1
if($w){[void][U.T]::ShowWindow($w,0);[void][N]::SetWindowPos($w,[IntPtr](-1),300,300,560,190,0x10);Start-Sleep -m 400;[void][U.T]::ShowWindow($w,4)
 "app: $(Wait 4000)"; Start-Sleep -m 700; & "$PSScriptRoot\shot.ps1" "$out\n2.png" 1900 1200 660 400
 $b=Banner; if($b){Send $b 0x200 250 90;Send $b 0x202 250 90;Start-Sleep -m 800;"click reached the page: $((Title $w) -eq 'CLICKED')"}; [void][U.T]::ShowWindow($w,0)}else{'Edge window not found'}
Get-CimInstance Win32_Process -Filter "name='msedge.exe'"|?{$_.CommandLine -like "*$dir*"}|%{Stop-Process -Id $_.ProcessId -Force -EA 0}
& "$PSScriptRoot\toast.ps1"; Start-Sleep 2; $h=Toast; "original hidden while ours shows: $(([N]::GetWindowLong($h,-20) -band 0x80020) -eq 0x80020)"
Stop-Process -Id $bar.Id -Force; Start-Sleep 1; "given back after a hard kill: $(([N]::GetWindowLong($h,-20) -band 0x80020) -eq 0)"; Trays
& "$PSScriptRoot\join.ps1" "$out\notify.png" @("$out\n1.png","$out\n2.png"); "see $out\notify.png"
