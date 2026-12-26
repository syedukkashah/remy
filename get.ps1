# Installs remy for the current user, or updates it. No administrator rights needed:
#   irm https://raw.githubusercontent.com/syedukkashah/remy/master/get.ps1 | iex
# With -From, it installs the programs in that folder instead of the latest release.
param([string]$From)

& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # The progress bar makes downloads very slow.
    $programs = 'remy.exe', 'remy-window.exe'

    $temp = $null
    if (-not $From) {
        [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
        $temp = Join-Path ([IO.Path]::GetTempPath()) "remy-$([guid]::NewGuid())"
        New-Item -ItemType Directory $temp | Out-Null
        $url = 'https://github.com/syedukkashah/remy/releases/latest/download/remy-windows-x64.zip'
        Write-Host "Downloading $url"
        Invoke-WebRequest $url -OutFile "$temp\remy.zip" -UseBasicParsing
        Expand-Archive "$temp\remy.zip" $temp
        $From = $temp
    }

    # The window updates itself only in this folder. See update.rs.
    $folder = Join-Path $env:LOCALAPPDATA 'Programs\remy'
    New-Item -ItemType Directory -Force $folder | Out-Null
    Remove-Item "$folder\*.old" -ErrorAction SilentlyContinue # Those that still run stay.
    foreach ($name in $programs) {
        $program = Join-Path $folder $name
        # Windows can't replace a program that is running, but it can rename it.
        if (Test-Path $program) { Move-Item $program "$program.$([guid]::NewGuid()).old" }
        Copy-Item (Join-Path $From $name) $program
    }
    if ($temp) { Remove-Item -Recurse -Force $temp }

    $shortcutPath = Join-Path ([Environment]::GetFolderPath('Programs')) 'remy.lnk'
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcutPath)
    $shortcut.TargetPath = Join-Path $folder 'remy-window.exe'
    $shortcut.WorkingDirectory = $HOME
    $shortcut.Description = 'A bash shell for Windows'
    $shortcut.Save()

    # Windows Terminal reads extra profiles from here, so the user's own settings stay untouched.
    $fragment = Join-Path $env:LOCALAPPDATA 'Microsoft\Windows Terminal\Fragments\remy'
    New-Item -ItemType Directory -Force $fragment | Out-Null
    $terminalProfile = @{
        name = 'remy'
        commandline = "`"$folder\remy.exe`""
        icon = "$folder\remy-window.exe"
        startingDirectory = '%USERPROFILE%'
    }
    $json = @{ profiles = @($terminalProfile) } | ConvertTo-Json -Depth 4
    [IO.File]::WriteAllText((Join-Path $fragment 'remy.json'), $json)

    Write-Host "Installed remy to $folder. Open it from the Start menu."
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        Write-Warning 'remy needs Git for Windows for commands like ls and grep. Install it with: winget install Git.Git'
    }
}
