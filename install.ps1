# Builds remy and its window, installs both to Cargo's bin folder, and adds remy to the Start menu
# and to Windows Terminal. Run it again to update.
# Close every remy window first: Windows can't replace a program that is running.
$ErrorActionPreference = 'Stop'

# The window looks for remy.exe in its own folder, so both have to go to the same place.
foreach ($package in $PSScriptRoot, (Join-Path $PSScriptRoot 'window')) {
    cargo install --path $package --locked --force
    if ($LASTEXITCODE -ne 0) { throw "Can't install $package." }
}

$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$remy = Join-Path $cargoHome 'bin\remy.exe'
$window = Join-Path $cargoHome 'bin\remy-window.exe'

$shortcutPath = Join-Path ([Environment]::GetFolderPath('Programs')) 'remy.lnk'
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcutPath)
$shortcut.TargetPath = $window
$shortcut.WorkingDirectory = $HOME
$shortcut.Description = 'A bash shell for Windows'
$shortcut.Save()

# Windows Terminal reads extra profiles from here, so the user's own settings stay untouched.
$dir = Join-Path $env:LOCALAPPDATA 'Microsoft\Windows Terminal\Fragments\remy'
New-Item -ItemType Directory -Force $dir | Out-Null
$json = @{ profiles = @(@{ name = 'remy'; commandline = "`"$remy`""; startingDirectory = '%USERPROFILE%' }) } |
    ConvertTo-Json -Depth 4
[IO.File]::WriteAllText((Join-Path $dir 'remy.json'), $json)

Write-Host "Installed $remy and $window."
Write-Host 'Open remy from the Start menu, or restart Windows Terminal to see the remy profile.'
