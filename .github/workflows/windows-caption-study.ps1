param([ValidateSet('color', 'separator')][string]$Variant)
$ErrorActionPreference = 'Stop'
$nesso = (Resolve-Path target/debug/nesso.exe).Path
$output = Join-Path $env:RUNNER_TEMP "nesso-caption-$Variant"
$layout = Join-Path $env:RUNNER_TEMP 'nesso-caption-layout'
New-Item $output, $layout -ItemType Directory -Force | Out-Null
$env:NESSO_LANGUAGE = 'en'

function Test-HeaderLayout($scene) {
    $treePath = Join-Path $layout "$scene-$Variant.json"
    & $nesso --scene $scene --theme light --size 900x480 --settle --tree $treePath
    if ($LASTEXITCODE) { throw "Could not render the $scene header." }
    $tree = Get-Content $treePath -Raw | ConvertFrom-Json -AsHashtable
    $buttons = $tree.elements | Where-Object { $_.role -eq 'button' -and $_.rect[1] -lt 40 -and $_.rect[1] -ge 0 }
    $positions = $buttons | ForEach-Object { "$($_.label): $($_.rect -join ',')" } | Sort-Object
    $positionsPath = Join-Path $layout "$scene-buttons.txt"
    if ($Variant -eq 'color') {
        Set-Content $positionsPath $positions
        return
    }
    $divider = @($tree.elements | Where-Object { $_.key -eq 'caption-divider' })
    $minimize = $buttons | Where-Object { $_.key -eq 'rune-caption-minimize' }
    if ($divider.Count -ne 1 -or !$minimize) { throw "$scene should have one separator by Minimize." }
    $rect = $divider[0].rect
    $gap = $minimize.rect[0] - $rect[0] - $rect[2]
    if ([Math]::Abs($gap - 6.5) -gt 1 -or $rect[1] -ne 11 -or $rect[2] -ne 1 -or $rect[3] -ne 18) {
        throw "$scene separator is misplaced: rect $rect, gap $gap."
    }
    if (Compare-Object (Get-Content $positionsPath) $positions) { throw "$scene header buttons moved." }
    Write-Output "$scene at 900x480: one centered separator, $gap points before the caption, buttons unmoved."
}

$layoutErrors = @(
    foreach ($scene in 'concept', 'hidden-details', 'review', 'graph') {
        try {
            # Keep the pictures even if an automated layout comparison fails.
            Test-HeaderLayout $scene | Out-Host
        } catch { $_ }
    }
)

# Reuse the native desktop probe's window declarations.
$probe = git show d6a37d2:.github/workflows/windows-visual.ps1 | Out-String
if ($LASTEXITCODE) { throw 'Could not load the native capture declarations.' }
$native = [regex]::Match($probe, '(?s)Add-Type -AssemblyName System\.Windows\.Forms.*?(?=\$screen = )').Value
if (!$native) { throw 'Could not find the native capture declarations.' }
& ([ScriptBlock]::Create($native))

$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$desktop = New-Object -ComObject Shell.Application
$desktop.MinimizeAll()
if (![NessoWindow]::FreeConsole()) { throw 'Cannot detach the desktop test driver from its console.' }
$shots = @(@('concept', 'light'), @('concept', 'dark'))
if ($Variant -eq 'separator') { $shots += ,@('hidden-details', 'light') }
foreach ($shot in $shots) {
    $scene, $appearance = $shot
    $start = [Diagnostics.ProcessStartInfo]::new($nesso)
    $start.UseShellExecute = $false
    foreach ($arg in '--scene', $scene, '--theme', $appearance, '--size', '900x480') {
        $start.ArgumentList.Add($arg)
    }
    $program = [Diagnostics.Process]::Start($start)
    try {
        $ready = $false
        $rect = [NessoWindow+Rect]::new()
        for ($i = 0; $i -lt 200 -and !$program.HasExited; $i++) {
            $program.Refresh()
            $window = $program.MainWindowHandle
            if ($window -ne 0 -and [NessoWindow]::GetClientRect($window, [ref]$rect) -and
                $rect.Right -eq 900 -and $rect.Bottom -eq 480) {
                $ready = $true
                break
            }
            Start-Sleep -Milliseconds 100
        }
        if (!$ready) { throw "No 900x480 window for $scene $appearance." }
        [NessoWindow]::SetWindowPos($window, [IntPtr]::Zero, $screen.Left + 10, $screen.Top + 10, 0, 0, 0x0005) | Out-Null
        [NessoWindow]::SetForegroundWindow($window) | Out-Null
        Start-Sleep -Milliseconds 750
        $bitmap = [Drawing.Bitmap]::new($screen.Width, $screen.Height)
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
            $bitmap.Save("$output\desktop-$Variant-$scene-$appearance-900x480.png", [Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $graphics.Dispose()
            $bitmap.Dispose()
        }
        Write-Output "Captured $Variant, $scene, $appearance at 900x480."
        if (![NessoWindow]::PostMessageW($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) -or
            !$program.WaitForExit(10000) -or $program.ExitCode) {
            throw 'Could not close the native window cleanly.'
        }
    } finally {
        if (!$program.HasExited) { $program.Kill() }
    }
}
if ($layoutErrors.Count) { throw ($layoutErrors -join "`n") }
exit 0
