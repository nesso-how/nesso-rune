param([switch]$Child)
$ErrorActionPreference = 'Stop'
$directory = Join-Path $env:RUNNER_TEMP 'nesso-console-probe'
$log = Join-Path $directory 'results.txt'

if ($Child) {
    try {
        Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class ProbeConsole {
    [DllImport("kernel32.dll")] public static extern uint GetConsoleProcessList(uint[] ids, uint length);
    [DllImport("kernel32.dll")] public static extern bool SetConsoleCtrlHandler(IntPtr callback, bool ignore);
    [DllImport("kernel32.dll")] public static extern bool GenerateConsoleCtrlEvent(uint control, uint group);
}
'@
        $ids = [uint[]]::new(8)
        if ([ProbeConsole]::GetConsoleProcessList($ids, $ids.Length) -ne 1 -or $ids[0] -ne $PID) {
            throw 'The probe does not own an isolated console.'
        }
        $console = $Host.UI.RawUI
        foreach ($mode in 'inherit', 'pipe') {
            $start = $console.CursorPosition.Y
            & "$directory\shim.exe" $mode show
            $code = $LASTEXITCODE
            $end = $console.CursorPosition.Y
            $area = [System.Management.Automation.Host.Rectangle]::new(0, $start, $console.BufferSize.Width - 1, $end)
            $cells = $console.GetBufferContents($area)
            $text = (-join ($cells | ForEach-Object Character)) -replace '[\x00 ]', ''
            Add-Content $log "$mode real console: exit=$code stdout=$($text.Contains('OUTè日本')) stderr=$($text.Contains('ERRè日本'))" -Encoding UTF8
        }

        foreach ($mode in 'baseline', 'inherit', 'pipe') {
            $ready = Join-Path $directory "$mode.pid"
            $start = [Diagnostics.ProcessStartInfo]::new()
            $start.UseShellExecute = $false
            $start.FileName = Join-Path $directory $(if ($mode -eq 'baseline') { 'console.exe' } else { 'shim.exe' })
            if ($mode -ne 'baseline') { $start.ArgumentList.Add($mode) }
            $start.ArgumentList.Add('wait')
            $start.ArgumentList.Add($ready)
            $parent = [Diagnostics.Process]::Start($start)
            $childProcess = $null
            try {
                for ($i = 0; $i -lt 100 -and !(Test-Path $ready); $i++) { Start-Sleep -Milliseconds 50 }
                $childProcess = [Diagnostics.Process]::GetProcessById([int](Get-Content $ready))
                if (![ProbeConsole]::SetConsoleCtrlHandler([IntPtr]::Zero, $true)) { throw 'Cannot ignore Ctrl+C in the driver.' }
                try {
                    if (![ProbeConsole]::GenerateConsoleCtrlEvent(0, 0)) { throw 'Cannot generate Ctrl+C in the isolated console.' }
                    $parentExited = $parent.WaitForExit(3000)
                    $childExited = $childProcess.WaitForExit(1000)
                    $code = if ($parentExited) { $parent.ExitCode.ToString('X8') } else { 'running' }
                    Add-Content $log "$mode Ctrl+C: console_exit=$code workload_exited=$childExited" -Encoding UTF8
                } finally {
                    [ProbeConsole]::SetConsoleCtrlHandler([IntPtr]::Zero, $false) | Out-Null
                }
            } finally {
                if (!$parent.HasExited) { $parent.Kill() }
                if ($childProcess -and !$childProcess.HasExited) { $childProcess.Kill() }
            }
        }
        exit 0
    } catch {
        Add-Content $log ($_ | Out-String) -Encoding UTF8
        exit 1
    }
}

New-Item $directory -ItemType Directory -Force | Out-Null
@'
#![cfg_attr(gui, windows_subsystem = "windows")]
use std::{env, fs, io::{self, Write}, process, thread, time::Duration};
fn main() {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("show") => {
            let out = writeln!(io::stdout(), "OUTè日本");
            let err = writeln!(io::stderr(), "ERRè日本");
            process::exit(if out.is_ok() && err.is_ok() { 37 } else { 38 });
        }
        Some("copy") => { io::copy(&mut io::stdin(), &mut io::stdout()).unwrap(); }
        Some("wait") => {
            fs::write(args.next().unwrap(), process::id().to_string()).unwrap();
            thread::sleep(Duration::from_secs(30));
        }
        _ => process::exit(2),
    }
}
'@ | Set-Content "$directory\worker.rs" -Encoding utf8NoBOM
@'
use std::{env, io, process::{self, Command, Stdio}, thread};
fn main() {
    let mut args = env::args_os().skip(1);
    let piped = args.next().unwrap() == "pipe";
    let app = env::current_exe().unwrap().with_file_name("window.exe");
    let mut command = Command::new(app);
    command.args(args);
    if piped {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    }
    let mut child = command.spawn().unwrap();
    if piped {
        let mut out = child.stdout.take().unwrap();
        let mut err = child.stderr.take().unwrap();
        thread::scope(|scope| {
            scope.spawn(move || io::copy(&mut out, &mut io::stdout()).unwrap());
            scope.spawn(move || io::copy(&mut err, &mut io::stderr()).unwrap());
        });
    }
    process::exit(child.wait().unwrap().code().unwrap_or(1));
}
'@ | Set-Content "$directory\shim.rs" -Encoding utf8NoBOM
rustc --version --verbose
rustc --edition 2024 "$directory\worker.rs" -o "$directory\console.exe"
if ($LASTEXITCODE) { throw 'Console probe did not build.' }
rustc --edition 2024 --cfg gui "$directory\worker.rs" -o "$directory\window.exe"
if ($LASTEXITCODE) { throw 'Window probe did not build.' }
rustc --edition 2024 "$directory\shim.rs" -o "$directory\shim.exe"
if ($LASTEXITCODE) { throw 'Console shim did not build.' }

Set-Content "$directory\in.txt" 'è日本' -Encoding utf8NoBOM -NoNewline
foreach ($mode in 'inherit', 'pipe') {
    foreach ($case in 'show', 'copy') {
        cmd.exe /d /c "`"$directory\shim.exe`" $mode $case <`"$directory\in.txt`" >`"$directory\out.txt`" 2>`"$directory\err.txt`""
        $code = $LASTEXITCODE
        $out = Get-Content "$directory\out.txt" -Raw -Encoding utf8
        $err = Get-Content "$directory\err.txt" -Raw -Encoding utf8
        Write-Output "$mode redirected $case`: exit=$code stdout='$out' stderr='$err'"
    }
}

$driver = Start-Process (Join-Path $PSHOME 'pwsh.exe') -ArgumentList "-NoProfile -File `"$PSCommandPath`" -Child" -PassThru
if (!$driver.WaitForExit(30000)) {
    $driver.Kill($true)
    if (Test-Path $log) { Get-Content $log }
    throw 'Timed out trying the isolated console.'
}
if (Test-Path $log) { Get-Content $log }
if ($driver.ExitCode) { throw "Probe driver failed with $($driver.ExitCode)." }
