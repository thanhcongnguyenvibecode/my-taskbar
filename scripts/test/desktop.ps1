# "Về màn hình chính" in the bar's menu: everything minimized, and back with a second press. Minimizes the user's windows for a moment.
. "$PSScriptRoot\lib.ps1"; NeedDev; StopRunning; StartBar $dev
Add-Type 'using System;using System.Runtime.InteropServices;public class K{[DllImport("user32.dll")]public static extern bool IsIconic(IntPtr h);[DllImport("dwmapi.dll")]static extern int DwmGetWindowAttribute(IntPtr h,int a,out int v,int s);public static bool Cloaked(IntPtr h){int v;DwmGetWindowAttribute(h,14,out v,4);return v!=0;}}'
$open=@(Get-Process|?{$_.MainWindowHandle -ne 0 -and $_.ProcessName -ne 'my-taskbar' -and [W]::IsWindowVisible($_.MainWindowHandle) -and ![K]::IsIconic($_.MainWindowHandle) -and ![K]::Cloaked($_.MainWindowHandle)})
function State($t){"$t`: " + (($open|%{"$($_.ProcessName) minimized=$([K]::IsIconic($_.MainWindowHandle))"}) -join ", ")}
function Desk{$r=Rect; BarClick ($r.r-$r.l-6) 0x205; $s=[W]::Panel(); Send $s 0x200 200 299; Send $s 0x202 200 299; Start-Sleep 1}
State 'before'; Desk; State 'pressed'; Desk; State 'pressed again'; StopBar
