# Is the bar in screenshots? Takes real ones with Win+PrtSc and Win+Shift+S, with the live glass. Into target\test\shot-*.png:
# before (no bar), the file of Win+PrtSc (bar; the file itself is removed again), Win+Shift+S (bar, dimmed), after (no bar).
# Presses real keys: only while nobody uses the PC. -Exe: another build.
param($Exe)
. "$PSScriptRoot\lib.ps1"; if(!$Exe){NeedDev;$Exe=$dev}; StopRunning
Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public class K{[DllImport("user32.dll")]public static extern void keybd_event(byte k,byte s,uint f,UIntPtr x);}'
function Down($k){[K]::keybd_event($k,0,1,[UIntPtr]::Zero)}; function Up($k){[K]::keybd_event($k,0,3,[UIntPtr]::Zero)}
function Shot($n){& "$PSScriptRoot\shot.ps1" "$out\shot-$n.png" 700 1350 1160 250}
StartBar $Exe; Shot 'before'
$dir=Join-Path ([Environment]::GetFolderPath('MyPictures')) 'Screenshots'; $had=@(Get-ChildItem $dir -Filter *.png -EA 0).FullName
Down 0x5B; Down 0x2C; Up 0x2C; Up 0x5B; Start-Sleep 2
$new=@(Get-ChildItem $dir -Filter *.png -EA 0|?{$_.FullName -notin $had}); "Win+PrtSc files: $($new.Count)"
foreach($f in $new){$i=[Drawing.Bitmap]::FromFile($f.FullName);$c=$i.Clone((New-Object Drawing.Rectangle 700,1350,1160,250),$i.PixelFormat);$c.Save("$out\shot-file.png");$c.Dispose();$i.Dispose();Remove-Item -LiteralPath $f.FullName}
Start-Sleep 4; Down 0x5B; Down 0x10; Down 0x53; Up 0x53; Up 0x10; Up 0x5B; Start-Sleep 2; Shot 'snip'; Down 0x1B; Up 0x1B
Start-Sleep 5; Shot 'after'; StopBar
& "$PSScriptRoot\join.ps1" "$out\shot.png" ('before','file','snip','after'|%{"$out\shot-$_.png"}|?{Test-Path $_}); "see $out\shot.png"
