$ErrorActionPreference = 'Stop'
$nesso = (Resolve-Path target/debug/nesso.exe).Path
$output = Join-Path $env:RUNNER_TEMP 'nesso-visual'
New-Item $output -ItemType Directory | Out-Null
$env:NESSO_LANGUAGE = 'en'

$version = [Diagnostics.FileVersionInfo]::GetVersionInfo($nesso)
if ($version.OriginalFilename -ne 'nesso.exe' -or $version.ProductName -ne 'Nesso Next') {
    throw "The executable has unexpected Windows version resources: $version"
}
Write-Output "Windows version resources: $($version.ProductName) $($version.FileVersion)"

foreach ($page in 'settings', 'settings-plugins', 'settings-backups', 'settings-sync', 'settings-agents', 'settings-about') {
    $languages = if ($page -eq 'settings-about') { 'en', 'it' } else { 'en' }
    foreach ($language in $languages) {
        $env:NESSO_LANGUAGE = $language
        $name = "$page-$language"
        & $nesso --scene $page --theme light --size 900x480 --settle --snap "$output\$name.png" --tree "$output\$name.json"
        if ($LASTEXITCODE -ne 0) { throw "Could not render $name." }
        $tree = Get-Content "$output\$name.json" -Raw | ConvertFrom-Json -AsHashtable
        $dialog = $tree.elements | Where-Object { $_.key -eq 'settings-dialog-dialog' }
        $minimize = $tree.elements | Where-Object { $_.key -eq 'rune-caption-minimize' }
        if (!$dialog -or !$minimize -or $dialog.rect[1] -lt ($minimize.rect[1] + $minimize.rect[3])) {
            throw "$name overlaps the caption buttons or is missing from the layout."
        }
    }
}
$env:NESSO_LANGUAGE = 'en'

Add-Type -AssemblyName System.Windows.Forms
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class NessoWindow {
    [DllImport("kernel32.dll")] public static extern bool FreeConsole();
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool AttachConsole(uint process);
    [DllImport("user32.dll")] public static extern IntPtr GetWindowDpiAwarenessContext(IntPtr window);
    [DllImport("user32.dll")] public static extern bool AreDpiAwarenessContextsEqual(IntPtr a, IntPtr b);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    public static int ConsoleAttachError(uint process) {
        if (!AttachConsole(process)) return Marshal.GetLastWin32Error();
        FreeConsole();
        return 0;
    }
}
'@
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
if ($screen.Width -lt 1120 -and (Get-Command Set-DisplayResolution -ErrorAction SilentlyContinue)) {
    try {
        Set-DisplayResolution -Width 1280 -Height 800 -Force
        $screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    } catch {
        Write-Output "Cannot enlarge the runner screen: $_"
    }
}
$normal = if ($screen.Width -ge 1120 -and $screen.Height -ge 780) { '1100x720' } else { '1000x660' }
if ($normal -ne '1100x720') { Write-Output "Using $normal on the smaller runner display." }
$desktop = New-Object -ComObject Shell.Application
$desktop.MinimizeAll()
if (![NessoWindow]::FreeConsole()) { throw 'Cannot detach the desktop test driver from its console.' }
Write-Output "Main screen is $($screen.Width)x$($screen.Height)."
foreach ($appearance in 'light', 'dark') {
    foreach ($size in $normal, '900x480') {
        $width, $height = $size.Split('x')
        $start = [Diagnostics.ProcessStartInfo]::new($nesso)
        $start.UseShellExecute = $false
        foreach ($arg in '--scene', 'concept', '--theme', $appearance, '--size', $size) {
            $start.ArgumentList.Add($arg)
        }
        $program = [Diagnostics.Process]::Start($start)
        try {
            $rect = [NessoWindow+Rect]::new()
            $ready = $false
            for ($i = 0; $i -lt 200 -and !$program.HasExited; $i++) {
                $program.Refresh()
                $window = $program.MainWindowHandle
                if ($window -ne 0 -and [NessoWindow]::GetClientRect($window, [ref]$rect) -and
                    $rect.Right -eq [int]$width -and $rect.Bottom -eq [int]$height) {
                    $ready = $true
                    break
                }
                Start-Sleep -Milliseconds 100
            }
            if (!$ready) { throw "No ${size} native window to capture (last client $($rect.Right)x$($rect.Bottom))." }
            $attach = [NessoWindow]::ConsoleAttachError($program.Id)
            if ($attach -ne 6) {
                throw "Expected no console on desktop launch; attaching returned Windows error $attach."
            }
            $context = [NessoWindow]::GetWindowDpiAwarenessContext($window)
            if (![NessoWindow]::AreDpiAwarenessContextsEqual($context, [IntPtr](-4))) {
                throw 'Nesso is not Per-Monitor V2 DPI-aware.'
            }
            Write-Output "$appearance ${size}: client is $($rect.Right)x$($rect.Bottom)."
            [NessoWindow]::SetWindowPos($window, [IntPtr]::Zero, $screen.Left + 10, $screen.Top + 10, 0, 0, 0x0005) | Out-Null
            [NessoWindow]::SetForegroundWindow($window) | Out-Null
            Start-Sleep -Milliseconds 750
            $bitmap = [Drawing.Bitmap]::new($screen.Width, $screen.Height)
            $graphics = [Drawing.Graphics]::FromImage($bitmap)
            try {
                $graphics.CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
                $bitmap.Save("$output\desktop-$appearance-$size.png", [Drawing.Imaging.ImageFormat]::Png)
            } finally {
                $graphics.Dispose()
                $bitmap.Dispose()
            }
            if (![NessoWindow]::PostMessageW($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) -or
                !$program.WaitForExit(10000) -or $program.ExitCode) {
                throw 'Could not close the native window cleanly.'
            }
        } finally {
            if (!$program.HasExited) { $program.Kill() }
        }
    }
}
exit 0
