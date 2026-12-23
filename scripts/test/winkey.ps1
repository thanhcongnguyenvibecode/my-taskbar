# The Windows key on its own opens and closes the Start panel, with the focus; Windows+R stays Windows' own. Presses real
# keys for some seconds: only while nobody uses the PC. Picture in target\test\winkey.png.
. "$PSScriptRoot\lib.ps1"; NeedDev; StopRunning
Add-Type 'using System;using System.Text;using System.Runtime.InteropServices;public class K{[DllImport("user32.dll")]public static extern void keybd_event(byte k,byte s,uint f,UIntPtr x);[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern short GetAsyncKeyState(int k);[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
public static string Front(){uint p;GetWindowThreadProcessId(GetForegroundWindow(),out p);return System.Diagnostics.Process.GetProcessById((int)p).ProcessName;}}'
function Key($k,$up){[K]::keybd_event($k,0,$(if($up){2}else{0}),[UIntPtr]::Zero);Start-Sleep -m 40}
function Tap($k){Key $k;Key $k $true}
StartBar $dev '--still'; $p=[W]::Panel()
Tap 0x5B; Start-Sleep 2; $r=PanelRect; "Win: panel $(PanelShown), front $([K]::Front()), centre $(($r.l+$r.r)/2)"
0x43,0x41,0x4C|%{Tap $_}; Start-Sleep -m 500; & "$PSScriptRoot\shot.ps1" "$out\winkey.png" 0 0 2560 1600
Tap 0x5B; Start-Sleep 1; "Win again: panel $(PanelShown), front $([K]::Front())"
Key 0x5B; Tap 0x52; Key 0x5B $true; Start-Sleep 1; "Win+R: panel $(PanelShown), front $([K]::Front())"; Tap 0x1B; Start-Sleep -m 500
"Win key stuck: $([K]::GetAsyncKeyState(0x5B) -lt 0)"; StopBar
