param([switch]$Child, [switch]$Hidden)
$ErrorActionPreference = 'Stop'
$directory = Join-Path $env:RUNNER_TEMP 'nesso-detached-probe'
$log = Join-Path $directory 'results.txt'

if ($Child -or $Hidden) {
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class ProbeConsole {
    [DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("kernel32.dll")] public static extern uint GetConsoleProcessList(uint[] ids, uint length);
    [DllImport("kernel32.dll")] public static extern bool SetConsoleCtrlHandler(IntPtr callback, bool ignore);
    [DllImport("kernel32.dll")] public static extern bool GenerateConsoleCtrlEvent(uint control, uint group);
}
'@
}
if ($Hidden) {
    try {
        $window = [ProbeConsole]::GetConsoleWindow()
        if ($window -ne [IntPtr]::Zero -and [ProbeConsole]::IsWindowVisible($window)) {
            throw 'The background process displayed a console window.'
        }
        Add-Content "$directory\starter.txt" "Hidden subprocess: no visible console (window handle $window)." -Encoding UTF8
        exit 0
    } catch {
        Add-Content "$directory\starter.txt" ($_ | Out-String) -Encoding UTF8
        exit 1
    }
}
if ($Child) {
    try {
        $ids = [uint[]]::new(8)
        if ([ProbeConsole]::GetConsoleProcessList($ids, $ids.Length) -ne 1 -or $ids[0] -ne $PID) {
            throw 'The probe does not own an isolated console.'
        }
        foreach ($shell in 'pwsh', 'cmd') {
            if ($shell -eq 'pwsh') {
                & "$directory\probe.exe" tty
            } else {
                cmd.exe /d /c "$directory\probe.exe tty"
            }
            if ($LASTEXITCODE -ne 37) { throw "$shell did not inherit real console streams: $LASTEXITCODE" }
            Add-Content $log "${shell}: console streams, Unicode writes and exit 37" -Encoding UTF8
        }
        $ready = Join-Path $directory 'ready'
        $start = [Diagnostics.ProcessStartInfo]::new("$directory\probe.exe")
        $start.UseShellExecute = $false
        $start.ArgumentList.Add('wait')
        $start.ArgumentList.Add($ready)
        $program = [Diagnostics.Process]::Start($start)
        try {
            for ($i = 0; $i -lt 100 -and !(Test-Path $ready); $i++) { Start-Sleep -Milliseconds 50 }
            if (!(Test-Path $ready)) { throw 'The console program was not ready.' }
            if (![ProbeConsole]::SetConsoleCtrlHandler([IntPtr]::Zero, $true)) { throw 'Cannot ignore Ctrl+C in the driver.' }
            if (![ProbeConsole]::GenerateConsoleCtrlEvent(0, 0) -or !$program.WaitForExit(3000)) { throw 'Ctrl+C did not stop the program.' }
            if ($program.ExitCode.ToString('X8') -ne 'C000013A') { throw "Unexpected Ctrl+C exit: $($program.ExitCode)" }
            Add-Content $log 'Ctrl+C stopped the console program (C000013A)' -Encoding UTF8
        } finally {
            if (!$program.HasExited) { $program.Kill() }
        }
        exit 0
    } catch {
        Add-Content $log ($_ | Out-String) -Encoding UTF8
        exit 1
    }
}

$build = [Environment]::OSVersion.Version.Build
Write-Output "Windows build $build"
if ($build -lt 26100) { throw 'Windows build 26100 or later is required.' }
New-Item $directory -ItemType Directory -Force | Out-Null
@'
#![cfg_attr(starter, windows_subsystem = "windows")]
use std::{env, fs, io::{self, IsTerminal, Read, Write}, os::windows::process::CommandExt, panic, process::{self, Command}, thread, time::Duration};
fn main() {
    let mut args = env::args_os().skip(1);
    let action = args.next().unwrap();
    let tty = [io::stdin().is_terminal(), io::stdout().is_terminal(), io::stderr().is_terminal()];
    let exe = env::current_exe().unwrap();
    let log = exe.with_file_name("starter.txt");
    let description = format!("{action:?} {tty:?}");
    let note = move |line: &str| {
        writeln!(fs::OpenOptions::new().create(true).append(true).open(&log).unwrap(), "{description} {line}").unwrap();
    };
    note("starting");
    panic::set_hook(Box::new(move |info| note(&info.to_string())));
    match action.to_str().unwrap() {
        "start" => {
            assert_eq!(tty, [false; 3]);
            let control = Command::new(exe.with_file_name("control.exe")).arg("tty").status().unwrap();
            let detached = Command::new(exe.with_file_name("probe.exe")).arg("detached").status().unwrap();
            assert_eq!(control.code(), Some(37), "unmodified console allocation");
            assert!(detached.success(), "detached launch: {detached}");
        }
        "detached" => {
            assert_eq!(tty, [false; 3]);
            let mut input = Vec::new();
            assert_eq!(io::stdin().read_to_end(&mut input).unwrap(), 0);
            writeln!(io::stdout(), "è日本").unwrap();
            writeln!(io::stderr(), "è日本").unwrap();
            assert!(Command::new(env::var_os("PROBE_PWSH").unwrap())
                .args(["-NoProfile", "-File"]).arg(env::var_os("PROBE_SCRIPT").unwrap()).arg("-Hidden")
                .creation_flags(0x0800_0000).status().unwrap().success());
        }
        "tty" => {
            assert_eq!(tty, [true; 3]);
            writeln!(io::stdout(), "OUTè日本").unwrap();
            writeln!(io::stderr(), "ERRè日本").unwrap();
            process::exit(37);
        }
        "copy" => {
            io::copy(&mut io::stdin(), &mut io::stdout()).unwrap();
            writeln!(io::stderr(), "ERRè日本").unwrap();
            process::exit(37);
        }
        "wait" => {
            assert_eq!(tty, [true; 3]);
            fs::write(args.next().unwrap(), b"ready").unwrap();
            thread::sleep(Duration::from_secs(30));
        }
        _ => process::exit(2),
    }
}
'@ | Set-Content "$directory\probe.rs" -Encoding utf8NoBOM
$manifest = (Resolve-Path crates/app/windows.manifest).Path
rustc --edition 2024 "$directory\probe.rs" -o "$directory\probe.exe" -C link-arg=/MANIFEST:EMBED "-Clink-arg=/MANIFESTINPUT:$manifest"
if ($LASTEXITCODE) { throw 'Detached probe did not build.' }
rustc --edition 2024 "$directory\probe.rs" -o "$directory\control.exe"
if ($LASTEXITCODE) { throw 'Control probe did not build.' }
rustc --edition 2024 --cfg starter "$directory\probe.rs" -o "$directory\starter.exe"
if ($LASTEXITCODE) { throw 'Explorer-like starter did not build.' }

$env:PROBE_PWSH = Join-Path $PSHOME 'pwsh.exe'
$env:PROBE_SCRIPT = $PSCommandPath
$starter = Start-Process "$directory\starter.exe" -ArgumentList start -PassThru
if (!$starter.WaitForExit(15000)) { $starter.Kill($true); throw 'Explorer-like launch timed out.' }
Get-Content "$directory\starter.txt"
Write-Output "Manifest setting embedded: $([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$directory\probe.exe")).Contains('consoleAllocationPolicy'))"
if ($starter.ExitCode) { throw "Explorer-like launch failed with $($starter.ExitCode)." }
Write-Output 'Explorer-like launch: unmodified console executable obtained a console; detached executable had usable null streams.'

Push-Location $directory
try {
    Set-Content in.txt 'è日本' -Encoding utf8NoBOM -NoNewline
    cmd.exe /d /c "type in.txt | probe.exe copy >out.txt 2>err.txt"
    if ($LASTEXITCODE -ne 37 -or (Get-Content out.txt -Raw).Trim() -ne 'è日本' -or
        (Get-Content err.txt -Raw).Trim() -ne 'ERRè日本') { throw 'cmd pipe or redirected streams failed.' }
    cmd.exe /d /c "probe.exe copy <in.txt >out.txt 2>err.txt"
    if ($LASTEXITCODE -ne 37 -or (Get-Content out.txt -Raw).Trim() -ne 'è日本') { throw 'cmd input file failed.' }
    $OutputEncoding = [Text.UTF8Encoding]::new($false)
    'è日本' | .\probe.exe copy >out.txt 2>err.txt
    if ($LASTEXITCODE -ne 37 -or (Get-Content out.txt -Raw).Trim() -ne 'è日本' -or
        (Get-Content err.txt -Raw).Trim() -ne 'ERRè日本') { throw 'PowerShell pipe or redirected streams failed.' }
    Write-Output 'cmd and PowerShell: Unicode pipes, files, separate streams, exit 37'
} finally {
    Pop-Location
}

$driver = Start-Process (Join-Path $PSHOME 'pwsh.exe') -ArgumentList "-NoProfile -File `"$PSCommandPath`" -Child" -PassThru
if (!$driver.WaitForExit(30000)) {
    $driver.Kill($true)
    throw 'Timed out trying the isolated console.'
}
if (Test-Path $log) { Get-Content $log }
if ($driver.ExitCode) { throw "Probe driver failed with $($driver.ExitCode)." }
exit 0
