# Tests, builds and packs dist\MyTaskbar-Setup.exe. To publish an update: raise `version` in Cargo.toml, run this,
# then create a GitHub release tagged v<version> with that file as its asset.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
cargo test --quiet; if ($LASTEXITCODE) { throw 'tests failed' }
cargo build --release --quiet; if ($LASTEXITCODE) { throw 'build failed (is the bar running from target\release?)' }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\my-taskbar.exe dist\MyTaskbar-Setup.exe -Force
Get-Item dist\MyTaskbar-Setup.exe | ForEach-Object { "$($_.FullName)  $([math]::Round($_.Length / 1KB)) KB  v$($_.VersionInfo.ProductVersion)" }
"sha256 $((Get-FileHash dist\MyTaskbar-Setup.exe).Hash.ToLower())"
