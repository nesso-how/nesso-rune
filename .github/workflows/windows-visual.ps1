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
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    public static int ConsoleAttachError(uint process) {
        if (!AttachConsole(process)) return Marshal.GetLastWin32Error();
        FreeConsole();
        return 0;
    }
}
'@
if (![NessoWindow]::FreeConsole()) { throw 'Cannot detach the desktop test driver from its console.' }
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
Write-Output "Main screen is $($screen.Width)x$($screen.Height)."
foreach ($appearance in 'light', 'dark') {
    foreach ($size in '1100x720', '900x480') {
        $start = [Diagnostics.ProcessStartInfo]::new($nesso)
        $start.UseShellExecute = $false
        foreach ($arg in '--scene', 'concept', '--theme', $appearance, '--size', $size) {
            $start.ArgumentList.Add($arg)
        }
        $program = [Diagnostics.Process]::Start($start)
        try {
            for ($i = 0; $i -lt 100 -and !$program.HasExited; $i++) {
                $program.Refresh()
                if ($program.MainWindowHandle -ne 0) { break }
                Start-Sleep -Milliseconds 100
            }
            $window = $program.MainWindowHandle
            if ($program.HasExited -or $window -eq 0) { throw 'No native window to capture.' }
            $attach = [NessoWindow]::ConsoleAttachError($program.Id)
            if ($attach -ne 6) {
                throw "Expected no console on desktop launch; attaching returned Windows error $attach."
            }
            $context = [NessoWindow]::GetWindowDpiAwarenessContext($window)
            if (![NessoWindow]::AreDpiAwarenessContextsEqual($context, [IntPtr](-4))) {
                throw 'Nesso is not Per-Monitor V2 DPI-aware.'
            }
            $rect = [NessoWindow+Rect]::new()
            if (![NessoWindow]::GetClientRect($window, [ref]$rect)) { throw 'Cannot get the window dimensions.' }
            Write-Output "$appearance ${size}: client is $($rect.Right)x$($rect.Bottom)."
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
            if (!$program.CloseMainWindow() -or !$program.WaitForExit(10000) -or $program.ExitCode) {
                throw 'Could not close the native window cleanly.'
            }
        } finally {
            if (!$program.HasExited) { $program.Kill() }
        }
    }
}
exit 0
