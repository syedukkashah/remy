# Builds remy and its window from this folder, and installs them. Run it again to update.
# To install a release without building it, use get.ps1.
$ErrorActionPreference = 'Stop'

$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
cargo build --release --workspace --locked --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
$target = (cargo metadata --no-deps --format-version 1 --manifest-path $manifest | ConvertFrom-Json).target_directory
& (Join-Path $PSScriptRoot 'get.ps1') -From (Join-Path $target 'release')
