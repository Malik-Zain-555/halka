# Builds dist\Halka-Setup.exe, the one file to give to a PC. Not signed yet, so Windows may warn about it.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
cargo build --release --locked --manifest-path "$root\Cargo.toml"
if ($LASTEXITCODE) { throw 'The build failed.' }
$dist = "$root\dist"; New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item "$root\target\release\Halka.exe" "$dist\Halka-Setup.exe" -Force
$hash = (Get-FileHash "$dist\Halka-Setup.exe" -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText("$dist\SHA256SUMS.txt", "$hash  Halka-Setup.exe`n")
"$dist\Halka-Setup.exe  $hash"
