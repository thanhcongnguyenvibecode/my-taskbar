# Builds target\dev from a patched copy of the source, never touching src itself:
# Edge windows count as Zalo's notification, and the environment variable SIM_PC hides battery and brightness.
# SIM_SCALE=3 draws at 300 % and SIM_LOW=1 makes the screen 768 px high.
# -Ota: unpatched, but asking http://localhost:8765/latest.json for updates (for lifecycle.ps1).
param([switch]$Ota)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path; $copy="$root\target\dev-src"
foreach($d in 'src','assets','.cargo'){robocopy "$root\$d" "$copy\$d" /MIR /NJH /NJS /NFL /NDL | Out-Null; if($LASTEXITCODE -ge 8){throw "copying $d failed"}}
Copy-Item "$root\Cargo.toml","$root\Cargo.lock","$root\build.rs" $copy
function Patch($file,$from,$to){$p="$copy\$file";$s=[IO.File]::ReadAllText($p);if(!$s.Contains($from)){throw "$file changed: update build-dev.ps1"};[IO.File]::WriteAllText($p,$s.Replace($from,$to))}
if($Ota){$env:UPDATE_API='http://localhost:8765/latest.json'}
else{
 Patch 'src\system\toasts.rs' '[(&str, &str); 1] = [(r"\zalo.exe", "Zalo")]' '[(&str, &str); 2] = [(r"\zalo.exe", "Zalo"), (r"\msedge.exe", "Zalo")]'
 Patch 'src\bar\mod.rs' 'let mut s = dx as f32 / 96.0;' 'let mut s = std::env::var("SIM_SCALE").ok().and_then(|v| v.parse().ok()).unwrap_or(dx as f32 / 96.0);'
 Patch 'src\bar\mod.rs' 'self.monitor = info.rcMonitor;' 'self.monitor = info.rcMonitor; if std::env::var_os("SIM_LOW").is_some() { self.monitor.top = self.monitor.bottom - 768; }'
 # Minimize or restore the window in wParam as a click on its icon would, without having to find that icon.
 Patch 'src\bar\mod.rs' 'WM_TOASTS => self.show_toasts(),' 'WM_TOASTS => self.show_toasts(), m if m == WM_APP + 99 => { let h = HWND(e.w.0 as _); self.out.push(if unsafe { IsIconic(h) }.as_bool() { Cross::Bring(h) } else { Cross::Minimize(h) }) }'
 # SIM_TRAY=<text>: only tray icons whose name starts with it (tray.ps1).
 Patch 'src\system\tray.rs' 'let mut all = icons();' 'let mut all = icons(); if let Ok(t) = std::env::var("SIM_TRAY") { all.retain(|i| i.tip.starts_with(&t)); }'
 # WM_APP+98 hangs it for good (hang.ps1).
 Patch 'src\bar\mod.rs' 'WM_TRAY => self.tray_changed(),' 'WM_TRAY => self.tray_changed(), m if m == WM_APP + 98 => loop { std::thread::sleep(std::time::Duration::from_secs(1)) },'
 # SIM_TWO=1: the right half of the screen plays the main one, the left half another. Only one can be duplicated: that
 # one's glass has no picture.
 Patch 'src\bar\mod.rs' 'self.monitor = info.rcMonitor;' 'self.monitor = info.rcMonitor; if std::env::var_os("SIM_TWO").is_some() { let mid = (self.monitor.left + self.monitor.right) / 2; if self.main { self.monitor.left = mid } else { self.monitor.right = mid } }'
 Patch 'src\bar\all.rs' 'let want = taskbar::others();' 'let mut want = taskbar::others(); if std::env::var_os("SIM_TWO").is_some() { want.push((HWND::default(), self.all[0].mon)); }'
 # FRAMES=<file>: first how many pictures of the desktop came in; on quitting, for every frame the microseconds since the one before (0 if nothing was moving in between) and those it took to draw (smooth.ps1).
 Patch 'src\main.rs' 'mod window;' 'mod window; static FRAMES: std::sync::Mutex<Vec<(u128, u128)>> = std::sync::Mutex::new(vec![]); pub static PICTURES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);'
 Patch 'src\main.rs' 'bar.frame();' '{ let t = std::time::Instant::now(); let gap = LAST.lock().unwrap().replace(t).map_or(0, |l| (t - l).as_micros()); bar.frame(); FRAMES.lock().unwrap().push((gap, t.elapsed().as_micros())); if !bar.busy() { *LAST.lock().unwrap() = None; } }'
 Patch 'src\main.rs' 'bar.end();' 'bar.end(); if let Some(f) = std::env::var_os("FRAMES") { let _ = std::fs::write(f, format!("{} pictures\n", PICTURES.load(std::sync::atomic::Ordering::SeqCst)) + &FRAMES.lock().unwrap().iter().map(|(g, w)| format!("{g} {w}\n")).collect::<String>()); }'
 Patch 'src\render\capture.rs' 'self.publish(bg, r);' 'self.publish(bg, r); crate::PICTURES.fetch_add(1, SeqCst);'
 $f='pub fn power() -> Option<(u32, bool)> {'; Patch 'src\system\controls.rs' $f ($f+' if std::env::var_os("SIM_PC").is_some() { return None; }')
 $f='pub fn known() -> Vec<Screen> {'; Patch 'src\system\brightness.rs' $f ($f+' if std::env::var_os("SIM_PC").is_some() { return vec![]; }')
}
Push-Location $copy
try{cargo build --release --quiet --target-dir "$root\target\dev"; if($LASTEXITCODE){throw 'build failed'}}finally{Pop-Location;$env:UPDATE_API=$null}
"built $root\target\dev\release\my-taskbar.exe$(if($Ota){' (asks localhost for updates)'})"
