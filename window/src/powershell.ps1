# Runs when PowerShell starts in the remy window. shell.rs explains the files.
if (Get-Module PSReadLine) {
    $__remy_dir = $env:REMY_WINDOW_DIR
    $__remy_read_line = $function:PSConsoleHostReadLine

    function __remy_report($state) {
        $folder = (Get-Location -PSProvider FileSystem).ProviderPath
        # Without a report, the prompt still works.
        try { [IO.File]::WriteAllText("$__remy_dir\state", "$state`n$folder") } catch {}
    }
    function PSConsoleHostReadLine {
        __remy_report idle
        try { & $__remy_read_line } finally { __remy_report busy }
    }
    Set-PSReadLineKeyHandler -Chord Alt+p -ScriptBlock {
        Set-Location -LiteralPath ([IO.File]::ReadAllText("$__remy_dir\go"))
        __remy_report idle
        [Microsoft.PowerShell.PSConsoleReadLine]::InvokePrompt()
    }
}
# Programs started from here, such as an editor with its own terminal, must not report too.
Remove-Item Env:REMY_WINDOW_DIR
