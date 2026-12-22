# Builds target\dev from a patched copy of the source, never touching src itself:
# Edge windows count as Zalo's notification, and the environment variable SIM_PC hides battery and brightness.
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
 foreach($f in 'pub fn power() -> Option<(u32, bool)> {','pub fn brightness() -> Option<f32> {'){Patch 'src\system\controls.rs' $f ($f+' if std::env::var_os("SIM_PC").is_some() { return None; }')}
}
Push-Location $copy
try{cargo build --release --quiet --target-dir "$root\target\dev"; if($LASTEXITCODE){throw 'build failed'}}finally{Pop-Location;$env:UPDATE_API=$null}
"built $root\target\dev\release\my-taskbar.exe$(if($Ota){' (asks localhost for updates)'})"
