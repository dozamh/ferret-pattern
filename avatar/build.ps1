# Builds the Ferret Fit window into "avatar/Ferret Fit", where Ferret Pattern finds it.
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
cargo build --release --target-dir ../target/avatar-build
if ($LASTEXITCODE) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force "Ferret Fit" | Out-Null
Copy-Item ../target/avatar-build/release/ferret_fit.exe "Ferret Fit/ferret_fit.exe" -Force
