param([switch]$WindowShell)
$ErrorActionPreference = 'Stop'

if ($WindowShell) {
    & $env:NESSO_SMOKE_EXE
    exit $LASTEXITCODE
}

$nesso = (Resolve-Path target/debug/nesso.exe).Path
$env:NESSO_SMOKE_EXE = $nesso
$env:NESSO_DATA = Join-Path $env:TEMP "nesso-smoke-$PID"
$env:NESSO_LANGUAGE = 'en'
$OutputEncoding = [Text.UTF8Encoding]::new($false)
New-Item $env:NESSO_DATA -ItemType Directory | Out-Null
Push-Location $env:NESSO_DATA
try {
    Set-Content settings.json '{"agents":{"smoke":"read"}}'
    Set-Content input.ts '"è日本"' -Encoding utf8NoBOM -NoNewline
    $script = Get-Content input.ts -Raw -Encoding utf8

    $answer = $script | & $nesso run --as smoke
    if ($LASTEXITCODE -ne 0 -or ($answer | ConvertFrom-Json) -cne 'è日本') {
        throw "PowerShell pipe failed: $answer"
    }

    $env:PATH = "$(Split-Path $nesso);$env:PATH"
    cmd.exe /d /c 'nesso.exe run --as smoke <input.ts >out.txt 2>err.txt'
    if ($LASTEXITCODE -ne 0 -or (Get-Content out.txt -Raw -Encoding utf8 | ConvertFrom-Json) -cne 'è日本' -or
        (Get-Item err.txt).Length -ne 0) { throw 'cmd Unicode input or output redirection failed.' }
    cmd.exe /d /c 'nesso.exe window --as smoke >out.txt 2>err.txt'
    if ($LASTEXITCODE -ne 1 -or (Get-Item out.txt).Length -ne 0 -or
        (Get-Content err.txt -Raw) -notmatch 'window-closed') { throw 'cmd error stream or exit code failed.' }
    Write-Output 'PowerShell and cmd: UTF-8 input and output, pipe, files, separate streams, exit 0 and 1.'

    $hint = & $nesso plugin new '.\My plugins\reading-list'
    if ($LASTEXITCODE -ne 0 -or $hint -cne 'Written. Try it with: nesso plugin test ".\My plugins\reading-list"') {
        throw "Expected a pasteable command with native path separators: $hint"
    }
    $command = $hint.Substring('Written. Try it with: '.Length)
    $answer = Invoke-Expression $command
    if ($LASTEXITCODE -ne 0 -or !(($answer | ConvertFrom-Json).ok)) { throw "PowerShell plugin test failed: $answer" }
    Set-Content plugin-test.cmd '@echo off', $command
    $answer = cmd.exe /d /c plugin-test.cmd
    if ($LASTEXITCODE -ne 0 -or !(($answer | ConvertFrom-Json).ok)) {
        throw "cmd plugin test failed: $answer"
    }
    Write-Output 'The generated plugin command worked in both shells with a Windows path containing spaces.'

    $shell = Start-Process (Join-Path $PSHOME 'pwsh.exe') -ArgumentList "-NoProfile -File `"$PSCommandPath`" -WindowShell" -PassThru
    try {
        $window = $null
        for ($i = 0; $i -lt 100 -and !$shell.HasExited; $i++) {
            $window = Get-Process -Name nesso -ErrorAction SilentlyContinue |
                Where-Object { $_.Path -eq $nesso -and $_.MainWindowHandle -ne 0 } |
                Select-Object -First 1
            if ($window -and (Test-Path nesso.sock)) { break }
            Start-Sleep -Milliseconds 100
        }
        if (!$window -or $shell.HasExited) { throw 'No Nesso window waiting in PowerShell.' }
        $answer = & $nesso window --as smoke
        if ($LASTEXITCODE -ne 0 -or !$answer) { throw "No agent reply from the open window: $answer" }
        if (!$window.CloseMainWindow() -or !$shell.WaitForExit(10000) -or $shell.ExitCode -ne 0) {
            throw 'PowerShell did not return successfully after closing Nesso.'
        }
    } finally {
        if (!$shell.HasExited) { $shell.Kill($true) }
    }

    $answer = & $nesso run -e '42' --as smoke
    if ($LASTEXITCODE -ne 0 -or $answer -ne '42') { throw "Agent command failed after closing: $answer" }
    Write-Output 'PowerShell waited until Nesso closed; agent commands worked during and after the window.'
} finally {
    Pop-Location
    Remove-Item $env:NESSO_DATA -Recurse -Force
}
exit 0
