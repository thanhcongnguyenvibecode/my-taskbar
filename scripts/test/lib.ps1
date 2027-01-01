# Shared by the tests: finds the bar's windows and drives them with posted messages, so the real mouse stays free.
# Written for this screen: 2560x1600 at 150 %. The windows are told apart by their styles (see CLAUDE.md).
Add-Type -TypeDefinition 'using System;using System.Text;using System.Collections.Generic;using System.Runtime.InteropServices; public class W{
[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindowExW(IntPtr p,IntPtr a,string c,IntPtr t);
[DllImport("user32.dll")]public static extern int GetWindowLongW(IntPtr h,int i);
[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
[DllImport("user32.dll")]public static extern bool PostMessageW(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
[StructLayout(LayoutKind.Sequential)]public struct R{public int l,t,r,b;}
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);
[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);
public static double Scale(){return GetDpiForWindow(Input())/96.0;}
public static IntPtr[] All(string c){var o=new List<IntPtr>();IntPtr a=IntPtr.Zero;while((a=FindWindowExW(IntPtr.Zero,a,c,IntPtr.Zero))!=IntPtr.Zero)o.Add(a);return o.ToArray();}
public static IntPtr Input(){foreach(var h in All("MyTaskbar"))if((GetWindowLongW(h,-20)&0x08080020)==0x08080000)return h;return IntPtr.Zero;}
public static IntPtr Panel(){foreach(var h in All("MyTaskbar"))if((GetWindowLongW(h,-20)&0x08000000)==0)return h;return IntPtr.Zero;}}'
[void][W]::SetProcessDpiAwarenessContext([IntPtr](-4))
function Trays{[W]::All('Shell_TrayWnd') | % {$p=0;[void][W]::GetWindowThreadProcessId($_,[ref]$p);"$((Get-Process -Id $p).ProcessName) visible=$([W]::IsWindowVisible($_))"}}
function Rect{$r=New-Object W+R;[void][W]::GetWindowRect([W]::Input(),[ref]$r);$r}

function Send($h,$m,$x,$y,$w=0){[void][W]::PostMessageW($h,$m,[IntPtr]$w,[IntPtr]([int]$x -bor ([int]$y -shl 16)))}
function BarClick($right,$m=0x202){$h=[W]::Input();$r=Rect;$x=$r.r-$r.l-$right;Send $h 0x200 $x 30;Send $h $m $x 30;Start-Sleep -m 700}
function PanelRect{$r=New-Object W+R;[void][W]::GetWindowRect([W]::Panel(),[ref]$r);$r}
function PanelShown{[W]::IsWindowVisible([W]::Panel())}
function PanelShot($out){$r=PanelRect;& "$PSScriptRoot\shot.ps1" $out $r.l $r.t ($r.r-$r.l) ([math]::Min(1600,$r.b+75)-$r.t)}
function StopBar{[void][W]::PostMessageW([W]::Input(),0x10,0,0);Start-Sleep -m 800}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type 'using System;using System.Runtime.InteropServices;public class N{[DllImport("user32.dll",CharSet=CharSet.Unicode)]public static extern IntPtr FindWindowEx(IntPtr p,IntPtr a,string c,string t);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);[DllImport("user32.dll",SetLastError=true)]public static extern int SetWindowLong(IntPtr h,int i,int v);[DllImport("user32.dll")]public static extern int GetWindowLong(IntPtr h,int i);[DllImport("user32.dll",SetLastError=true)]public static extern bool SetLayeredWindowAttributes(IntPtr h,uint c,byte a,uint f);[DllImport("user32.dll",SetLastError=true)]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int g,uint f);public struct R{public int l,t,r,b;}[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);[DllImport("dwmapi.dll")]public static extern int DwmSetWindowAttribute(IntPtr h,int a,ref int v,int s);}'
function Toast{[N]::FindWindowEx([IntPtr]::Zero,[IntPtr]::Zero,'Windows.UI.Core.CoreWindow','New notification')}

$root=(Resolve-Path "$PSScriptRoot\..\..").Path; $out="$root\target\test"; $dev="$root\target\dev\release\my-taskbar.exe"
New-Item -ItemType Directory -Force $out | Out-Null
function Running{@(Get-Process my-taskbar -EA 0).Count -gt 0}
function StopRunning{if(Running){StopBar;Start-Sleep 1}}
function StartBar($exe,$params=@()){$a=@{};if($params){$a.ArgumentList=$params};$script:bar=Start-Process $exe @a -PassThru -RedirectStandardError "$out\err.txt";Start-Sleep 4}
function NeedDev{if(!(Test-Path $dev)){throw 'run scripts\test\build-dev.ps1 first'}}
function Banner{[W]::All("MyTaskbar")|?{$e=[W]::GetWindowLongW($_,-20);($e -band 0x08000000) -and !($e -band 0x80000) -and [W]::IsWindowVisible($_)}}
function StripOn{[bool]([W]::All("MyTaskbar")|?{$e=[W]::GetWindowLongW($_,-20);($e -band 0x20) -and !($e -band 8) -and [W]::IsWindowVisible($_)})}
function Ex($h){[N]::GetWindowLong($h,-20).ToString('x')}
