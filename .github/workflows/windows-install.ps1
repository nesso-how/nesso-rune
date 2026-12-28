$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

function Wait-For($why, [scriptblock]$condition) {
    for ($i = 0; $i -lt 100; $i++) {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 200
    }
    throw "Timed out: $why"
}
function Click($label) {
    $tree = rune inspect --socket $env:RUNE_INSPECT_SOCKET tree | ConvertFrom-Json
    $button = $tree.tree.elements | Where-Object { !$_.inert -and $_.label -eq $label -and $_.role -in 'button','listitem' } | Select-Object -First 1
    if (!$button) { throw "No button '$label' in the real window" }
    $x, $y, $w, $h = $button.rect
    @{type='click'; x=$x+$w/2; y=$y+$h/2} | ConvertTo-Json -Compress | rune inspect --socket $env:RUNE_INSPECT_SOCKET input --stdin | Out-Null
}
function Key($name) {
    (rune-update-sign keygen --out "$scratch/$name.seed" | Select-String '^public_key_hex: ').Line.Split(' ')[1]
}
function Sign($name) {
    rune-update-sign manifest --app nesso-next --artifact desktop --channel stable --version $v2 --sequence 2 `
        --target "windows-x86_64=$zip@$url/nesso-windows-x86_64.zip" --key-file "$scratch/$name.seed" --out "$feed/latest-windows.json"
}
function Wait-Text($text) { rune inspect --socket $env:RUNE_INSPECT_SOCKET wait --text $text --timeout 30 | Out-Null }
function Run-Note($code) { $code | & $nesso run --as smoke | ConvertFrom-Json }

$scratch = Join-Path ([IO.Path]::GetTempPath()) 'nesso-install-smoke'
$data = "$scratch/Nesso"
$feed = "$scratch/feed"
$manifest = 'crates/app/Cargo.toml'
$cargo = Get-Content $manifest -Raw
$lock = Get-Content Cargo.lock -Raw
$v1 = [regex]::Match($cargo, '(?m)^version = "([^"]+)"').Groups[1].Value
$v2 = "$(([version]$v1).Major+1).0.0"
$exe = 'target/debug/nesso.exe'
$icon = (Resolve-Path crates/app/icon.ico).Path
$root = "$env:LOCALAPPDATA\Programs\Nesso Next"
$nesso = "$root\nesso.exe"
$user = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
$original = $user.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
$kind = if ($null -ne $original) { $user.GetValueKind('Path') }
$base = '%SystemRoot%\System32;;C:\Unused Path\'
$server = $window = $null

New-Item $scratch -ItemType Directory | Out-Null
try {
    rune bundle -p nesso-app --debug --bin-path $exe --icon $icon --format win-setup --out-dir "$scratch/v1"
    Set-Content $manifest ($cargo.Replace("version = `"$v1`"", "version = `"$v2`"")) -NoNewline
    cargo build --offline -p nesso-app
    rune bundle -p nesso-app --debug --bin-path $exe --icon $icon --format win-zip --out-dir $feed
    $zip = "$feed/nesso-windows-x86_64.zip"
    $env:NESSO_TEST_UPDATE_PORT = 18902
    $env:NESSO_TEST_UPDATE_KEYS = "$(Key 'primary'),$(Key 'spare')"
    Key 'other' | Out-Null
    $url = "http://127.0.0.1:$env:NESSO_TEST_UPDATE_PORT"
    Sign 'other'
    $server = Start-Process python -ArgumentList "-m http.server $env:NESSO_TEST_UPDATE_PORT --bind 127.0.0.1 --directory `"$feed`"" -PassThru
    Wait-For 'local update feed' { Test-NetConnection 127.0.0.1 -Port $env:NESSO_TEST_UPDATE_PORT -InformationLevel Quiet -WarningAction SilentlyContinue }

    $setup = "$scratch/v1/nesso-windows-x86_64-setup.exe"
    & $setup --quiet --no-launch
    if (!(Test-Path $nesso)) { throw 'Setup did not install Nesso' }
    $env:USERPROFILE = $scratch
    $env:NESSO_DATA = ''
    $env:NESSO_LANGUAGE = 'en'
    New-Item $data -ItemType Directory | Out-Null
    Set-Content "$data/nesso.db" 'unrelated'
    $PSNativeCommandUseErrorActionPreference = $false
    $refusal = & $nesso run -e '42' --as smoke 2>&1
    if ($LASTEXITCODE -eq 0 -or (Get-Content "$data/nesso.db") -ne 'unrelated' -or
        (Get-ChildItem $data -Force).Count -ne 1) { throw "An unrelated data folder was accepted or touched: $refusal" }
    Remove-Item "$data/nesso.db"
    Remove-Item $data
    $initial = & $nesso run -e '42' --as smoke 2>&1
    $PSNativeCommandUseErrorActionPreference = $true
    if (!(Test-Path "$data/.nesso-data")) { throw "The default data folder was not created: $initial (existing folder: $refusal)" }
    Set-Content "$data/settings.json" '{"agents":{"smoke":"edit"},"updates":false}'
    $env:RUNE_INSPECT_SOCKET = '\\.\pipe\nesso-install-smoke'
    $window = Start-Process $nesso -PassThru
    Wait-For 'editable window' { Test-Path "$data/nesso.sock" }
    $note = 'import nesso from "nesso"; nesso.list("concept")[0].fields.note;'
    Run-Note 'import nesso from "nesso"; nesso.run("concept.create", {name:"Windows smoke",note:"Survives an update"});' | Out-Null
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User
    Wait-For 'first backup' { Get-ChildItem "$data/backups/nesso-*.db" -ErrorAction SilentlyContinue }
    $backup = (Get-ChildItem "$data/backups/nesso-*.db" | Select-Object -First 1).FullName
    foreach ($path in $data, "$data/nesso.db", "$data/settings.json", "$data/nesso.sock", $backup) {
        $acl = Get-Acl $path
        $rules = $acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
        if (!$rules.Count -or @($rules | Where-Object { $_.IdentityReference -ne $sid }).Count -or
            ($path -ne $data -and !$rules[0].IsInherited)) { throw "Non-private ACL at $path" }
    }
    Write-Output 'Unsigned Setup opened an editable window. The unrelated folder and inherited ACL checks passed.'

    $user.SetValue('Path', $base, 'ExpandString')
    rune inspect --socket $env:RUNE_INSPECT_SOCKET wait --key settings --timeout 10 | Out-Null
    Click 'Settings'
    Click 'Agents'
    Wait-Text 'Agents need it to find Nesso'
    Click 'The nesso command in the terminal: Install'
    Wait-For 'PATH installation' { $user.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') -ceq "$base;$root" }
    if ($user.GetValueKind('Path') -ne 'ExpandString') { throw 'PATH type changed' }
    Wait-Text 'Installed in'
    rune inspect --socket $env:RUNE_INSPECT_SOCKET snap "$env:RUNNER_TEMP/nesso-settings.png" | Out-Null
    Click 'The nesso command in the terminal: Remove'
    Wait-For 'PATH removal' { $user.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') -ceq $base }
    Wait-Text 'Agents need it to find Nesso'
    Click 'The nesso command in the terminal: Install'
    Wait-For 'PATH reinstallation' { $user.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') -ceq "$base;$root" }
    $oldPath = $env:Path
    try {
        # A child of this test shell would otherwise inherit its old PATH, unlike a new Explorer shell.
        $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + $user.GetValue('Path')
        cmd.exe /d /c 'nesso help' | Out-Null
    } finally { $env:Path = $oldPath }
    Write-Output 'Agents Install and Remove preserved the raw PATH and its type; a fresh cmd found nesso.'

    Click 'About'
    $oldHash = (Get-FileHash $nesso).Hash
    Click 'Check now'
    Wait-Text 'Ed25519'
    if ((Get-FileHash $nesso).Hash -ne $oldHash) { throw 'The wrongly signed update replaced Nesso' }
    Write-Output 'Rune rejected the update signed with an unrelated key.'
    $expectedHash = (Get-FileHash $exe).Hash
    Sign 'primary'
    # SimpleHTTPServer's Last-Modified header only has second precision.
    [IO.File]::SetLastWriteTimeUtc("$feed/latest-windows.json", [DateTime]::UtcNow.AddSeconds(2))
    Click 'Check now'
    Wait-Text "Nesso $v2 is ready"
    Click 'Restart'
    if (!$window.WaitForExit(30000)) { throw 'v1 did not close for the update' }
    Wait-For 'v2 replaced and reopened Nesso' { (Test-Path "$data/nesso.sock") -and (Test-Path $nesso) -and (Get-FileHash $nesso).Hash -eq $expectedHash }
    if ((Run-Note $note) -cne 'Survives an update') { throw 'Note not found in v2' }
    $entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.nesso.next'
    Wait-For 'updated app registration' { (Get-ItemPropertyValue $entry DisplayVersion) -eq $v2 }
    $updates = "$env:LOCALAPPDATA/dev.nesso.next/updates/test-$env:NESSO_TEST_UPDATE_PORT"
    $state = Get-Content "$updates/updater-store.json" -Raw | ConvertFrom-Json
    if ($state.last_sequence.last_sequence -ne 2) { throw 'Update sequence was not kept outside the program' }
    Write-Output "The signed update replaced $v1 with $v2, reopened the window, and kept the note."

    & $nesso --uninstall --quiet
    Wait-For 'Rune uninstalled Nesso' { !(Test-Path $nesso) }
    if (($note | & $exe run --as smoke | ConvertFrom-Json) -cne 'Survives an update' -or
        $user.GetValue('Path', $null, 'DoNotExpandEnvironmentNames') -cne "$base;$root") { throw 'Uninstall changed the note or user PATH' }
    Write-Output 'Rune removed the program. The note and PATH entry stayed.'
} finally {
    if ($server -and !$server.HasExited) { $server.Kill() }
    if ($window -and !$window.HasExited) { $window.Kill() }
    if ($null -eq $original) { $user.DeleteValue('Path', $false) } else { $user.SetValue('Path', $original, $kind) }
    Set-Content $manifest $cargo -NoNewline
    Set-Content Cargo.lock $lock -NoNewline
}
