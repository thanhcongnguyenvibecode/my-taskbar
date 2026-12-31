# Windows+. and Windows+V: do the panels open, and does what is chosen arrive in the app that was in use? Also RAM.
# PRESSES REAL KEYS and clicks once, for some 20 seconds: waits until nobody has used the PC for 45 s, and gives up after 9 minutes.
# Pastes what is on the clipboard already, so that stays, and tells only how long it is. The bar that was running is started again.
. "$PSScriptRoot\lib.ps1"; NeedDev
Add-Type 'using System;using System.Runtime.InteropServices;public class K{[DllImport("user32.dll")]public static extern void keybd_event(byte k,byte s,uint f,UIntPtr x);[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern bool SetCursorPos(int x,int y);[DllImport("user32.dll")]public static extern void mouse_event(uint f,int x,int y,uint d,IntPtr e);[DllImport("user32.dll")]public static extern short GetAsyncKeyState(int k);}'
Add-Type -AssemblyName System.Windows.Forms
$target="$out\InsertTarget.exe"; & C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe /nologo /target:winexe "/out:$target" "$PSScriptRoot\insert-target.cs"
$until=(Get-Date).AddMinutes(9)
while([int64](& "$PSScriptRoot\idle.ps1") -lt 45000){if((Get-Date) -gt $until){'the PC is in use: nothing tested';exit 2};Start-Sleep 3}
function Key($k,$up){[K]::keybd_event($k,0,$(if($up){2}else{0}),[UIntPtr]::Zero);Start-Sleep -m 40}
function Tap($k){Key $k;Key $k $true}
function Win($k){Key 0x5B;Tap $k;Key 0x5B $true;Start-Sleep -m 900}
function Ram($t){"RAM $t $([math]::Round((Get-Process my-taskbar|measure PrivateMemorySize64 -Sum).Sum/1MB,1)) MB"}
$log="$out\insert.txt"; function Log{if(Test-Path $log){Get-Content $log -Raw}else{'nothing'}}
Remove-Item $log -EA 0
$before=(Get-Process my-taskbar -EA 0|select -First 1).Path; StopRunning; $was=[Windows.Forms.Cursor]::Position
try{
 StartBar $dev '--still'; Start-Sleep 5; Ram 'at rest'; $a=Start-Process $target -ArgumentList "`"$log`"" -PassThru; Start-Sleep 2; $a.Refresh(); $h=$a.MainWindowHandle
 [void][K]::SetCursorPos(500,350); [K]::mouse_event(2,0,0,0,[IntPtr]::Zero); [K]::mouse_event(4,0,0,0,[IntPtr]::Zero); Start-Sleep -m 500
 "the test window is in front: $([K]::GetForegroundWindow() -eq $h)"
 Win 0xBE; "Win+.: panel $(PanelShown), has the focus $([K]::GetForegroundWindow() -eq [W]::Panel())"; Ram 'emoji'
 $r=PanelRect; & "$PSScriptRoot\shot.ps1" "$out\insert-emoji.png" $r.l $r.t ($r.r-$r.l) ($r.b-$r.t)
 0x42,0x55,0x4E|%{Tap $_}; Start-Sleep -m 400; Tap 0x0D; Start-Sleep 1
 "chosen: panel $(PanelShown), back in the window $([K]::GetForegroundWindow() -eq $h), $(Log)"
 Win 0xBE; Win 0xBE; "Win+. twice: panel $(PanelShown)"
 $n=Log; Win 0x56; "Win+V: panel $(PanelShown), has the focus $([K]::GetForegroundWindow() -eq [W]::Panel())"; Start-Sleep 1; Ram 'clipboard'
 Tap 0x0D; Start-Sleep 2; "pasted: panel $(PanelShown), before ($n), now ($(Log))"
 Win 0x56; Tap 0x1B; Start-Sleep -m 500; "Esc: panel $(PanelShown), back in the window $([K]::GetForegroundWindow() -eq $h)"
 "a key is stuck: $([K]::GetAsyncKeyState(0x5B) -lt 0 -or [K]::GetAsyncKeyState(0x11) -lt 0)"
 Start-Sleep 4; Ram 'closed'; "bar alive: $(Running)"
}finally{Key 0x5B $true; Key 0x11 $true; [void][K]::SetCursorPos($was.X,$was.Y); if($a){Stop-Process -Id $a.Id -EA 0}; StopBar; Start-Sleep 1; if($before){explorer.exe $before}}
