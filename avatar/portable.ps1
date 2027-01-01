# Makes the version of Ferret Fit that runs alone, to send to a client:
# target/portable/Ferret-Fit-Portable-Windows.zip
Push-Location $PSScriptRoot
$flags = $env:CARGO_ENCODED_RUSTFLAGS
$crates = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
# nothing else has to be installed to run it, and the folder names of this computer stay out of it
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "-Ctarget-feature=+crt-static"
    "--remap-path-prefix=$crates=crates"
    "--remap-path-prefix=$(Split-Path $PSScriptRoot)=ferret"
) -join [char]0x1f
cargo build --release --locked --target-dir ../target/portable-build
$failed = $LASTEXITCODE
$env:CARGO_ENCODED_RUSTFLAGS = $flags
if ($failed) { Pop-Location; exit $failed }
$ErrorActionPreference = "Stop"
try {
    $out = "../target/portable/Ferret Fit"
    New-Item -ItemType Directory -Force $out | Out-Null
    Copy-Item ../target/portable-build/release/ferret_fit.exe "$out/Ferret Fit.exe" -Force
    Copy-Item "portable/Read me.txt" $out -Force
    Copy-Item ../LICENSE "$out/License.txt" -Force
    # (the tar of Windows also makes zips, which open everywhere)
    & "$env:SystemRoot/System32/tar.exe" -a -c -f ../target/portable/Ferret-Fit-Portable-Windows.zip -C ../target/portable "Ferret Fit"
    if ($LASTEXITCODE) { throw "the zip could not be written" }
    Get-Item ../target/portable/Ferret-Fit-Portable-Windows.zip
} finally {
    Pop-Location
}
