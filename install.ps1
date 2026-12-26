# Builds remy, installs it to Cargo's bin folder, and adds it to Windows Terminal.
# Close every remy window first: Windows can't replace a program that is running.
$ErrorActionPreference = 'Stop'

cargo install --path $PSScriptRoot --locked --force
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$remy = Join-Path $cargoHome 'bin\remy.exe'

# Windows Terminal reads extra profiles from here, so the user's own settings stay untouched.
$dir = Join-Path $env:LOCALAPPDATA 'Microsoft\Windows Terminal\Fragments\remy'
New-Item -ItemType Directory -Force $dir | Out-Null
$json = @{ profiles = @(@{ name = 'remy'; commandline = "`"$remy`""; startingDirectory = '%USERPROFILE%' }) } |
    ConvertTo-Json -Depth 4
[IO.File]::WriteAllText((Join-Path $dir 'remy.json'), $json)

Write-Host "Installed $remy. Restart Windows Terminal to see the remy profile."
