# Install, refuse a tampered update, update, measure, uninstall, put the user's Run entry back. Log: target\test\lifecycle.log
# Needs `build-dev.ps1 -Ota`, `release.ps1`, Python, and no running or installed bar.
# From an assistant's sandboxed shell the registry may be a private copy: run it in a real terminal.
. "$PSScriptRoot\lib.ps1"; NeedDev; $log="$out\lifecycle.log"; '' | Set-Content $log
function Log($t){$t | Tee-Object -FilePath $log -Append}
$dir="$env:LOCALAPPDATA\Programs\My Taskbar"; $exe="$dir\my-taskbar.exe"
$run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'; $un='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\My Taskbar'
$lnk="$env:APPDATA\Microsoft\Windows\Start Menu\Programs\My Taskbar.lnk"; $pins="$env:APPDATA\my-taskbar\pins.txt"
if((Test-Path $dir) -or (Get-Process my-taskbar -EA 0)){Log 'ABORT: already installed or running'; exit}
$old=(Get-ItemProperty $run).'My Taskbar'; $pinsWas=if(Test-Path $pins){(Get-FileHash $pins).Hash}
$new="$root\dist\MyTaskbar-Setup.exe"; $hash=(Get-FileHash $new).Hash.ToLower()
$web="$out\web"; New-Item -ItemType Directory -Force $web | Out-Null; Copy-Item $new $web -Force
function Feed($d){[IO.File]::WriteAllText("$web\latest.json",'{"tag_name":"v99.0.0","assets":[{"name":"MyTaskbar-Setup.exe","browser_download_url":"http://localhost:8765/MyTaskbar-Setup.exe","digest":"sha256:'+$d+'"}]}')}
Feed ('0'*64)
$srv=Start-Process python -ArgumentList '-m','http.server','8765','--bind','127.0.0.1','--directory',"`"$web`"" -PassThru -WindowStyle Hidden -RedirectStandardError "$out\web.log"
function UpdateRow{$h=[W]::Panel();$x=(22+100)*1.5;$y=(22+166)*1.5;Send $h 0x200 $x $y;Send $h 0x202 $x $y;Start-Sleep 7}
function OpenMenu{$r=Rect;BarClick ($r.r-$r.l-6) 0x205}
try{
 $p=Start-Process "$dev" -ArgumentList '--install' -PassThru -Wait; Start-Sleep 3
 $first=(Get-FileHash $exe).Hash.ToLower()
 Log "install exit=$($p.ExitCode) exe=$(Test-Path $exe) shortcut=$(Test-Path $lnk) version=$((Get-ItemProperty $un).DisplayVersion) run=$((Get-ItemProperty $run).'My Taskbar') running=$(@(Get-Process my-taskbar -EA 0).Count)"
 OpenMenu; Log "menu $(PanelShown)"; UpdateRow; UpdateRow; Start-Sleep 2
 Log "bad digest refused: $((Get-FileHash $exe).Hash.ToLower() -eq $first)"
 Feed $hash; UpdateRow; UpdateRow
 $s=[Diagnostics.Stopwatch]::StartNew(); while((Get-FileHash $exe -EA 0).Hash -ne $hash -and $s.Elapsed.TotalSeconds -lt 20){Start-Sleep -m 200}
 Start-Sleep 3; Log "updated: $((Get-FileHash $exe).Hash.ToLower() -eq $hash) running=$(@(Get-Process my-taskbar -EA 0).Count)"
 Log (Get-Content "$out\web.log" | Out-String)
 BarClick 70; BarClick 70; Log "--- idle, panel open=$(PanelShown)"; Log (& "$root\scripts\measure.ps1" -Seconds 12)
 1..3|%{BarClick 70;BarClick 70;BarClick 168;BarClick 168}
 BarClick 168; Log "--- control centre open (after 6 more panel openings) $(PanelShown)"; Log (& "$root\scripts\measure.ps1" -Seconds 6); BarClick 168
}finally{
 Stop-Process -Id $srv.Id -EA 0
 if(Test-Path $exe){$p=Start-Process $exe -ArgumentList '--uninstall','--quiet' -PassThru -Wait; Start-Sleep 5}
 Log "uninstall: dir gone=$(!(Test-Path $dir)) shortcut gone=$(!(Test-Path $lnk)) entry gone=$(!(Test-Path $un)) run gone=$(!(Get-ItemProperty $run).'My Taskbar') processes=$(@(Get-Process my-taskbar -EA 0).Count)"
 Log "pins untouched: $($pinsWas -eq $(if(Test-Path $pins){(Get-FileHash $pins).Hash}))"
 Trays | % {Log "$_"}
 if($old){Set-ItemProperty $run 'My Taskbar' $old}
 Log "run restored: $((Get-ItemProperty $run).'My Taskbar')"; Log 'DONE'
}
