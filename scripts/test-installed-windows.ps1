# Acceptance on a disposable GitHub Windows runner, never on a user machine.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$PackageDirectory)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or -not $env:RUNNER_TEMP) { throw 'Use a disposable GitHub Actions runner.' }
$data = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'com.xzcode.diffex'
if (Test-Path -LiteralPath $data) { throw "Refusing to touch existing workspace: $data" }
$root = Join-Path $env:RUNNER_TEMP ('diff-ex-native-' + [guid]::NewGuid().ToString('N'))
$files = Join-Path $root 'fixtures'
$install = Join-Path $root 'app'
$workspace = Join-Path $data 'workspace.json'
$primary = $null
$menuInstalled = $false
$menu = Join-Path $PSScriptRoot '../integrations/windows/Compare-Menu.ps1'
$registry = [Microsoft.Win32.Registry]::CurrentUser
$menuKeys = @('Software\Classes\*\shell\DiffEXCompare','Software\Classes\Directory\shell\DiffEXCompare')
foreach ($keyPath in $menuKeys) {
    $existing = $registry.OpenSubKey($keyPath)
    if ($existing) { $existing.Dispose(); throw "Existing menu on runner: $keyPath" }
}
# Rust canonicalize emits verbatim Windows paths (\\?\D:\...) while
# PowerShell Join-Path emits normal drive paths. Normalize for comparison,
# and additionally read the real target so a bad path cannot pass.
function Normalize-FilePath([string]$Path) {
    if ($Path.StartsWith('\\?\UNC\', [StringComparison]::OrdinalIgnoreCase)) { $Path = '\\' + $Path.Substring(8) }
    elseif ($Path.StartsWith('\\?\', [StringComparison]::OrdinalIgnoreCase)) { $Path = $Path.Substring(4) }
    return [IO.Path]::GetFullPath($Path)
}
function Wait-Workspace([string]$Stage) {
    $lastError = ''
    for ($i=0; $i -lt 100; $i++) {
        $primary.Refresh()
        if ($primary.HasExited) { throw "Desktop exited during $Stage with $($primary.ExitCode)" }
        try {
            $state = Get-Content -LiteralPath $workspace -Raw | ConvertFrom-Json
            $matches = @($state.sessions | Where-Object {
                $_.kind -eq 'text' -and $_.left.content -ceq ("left fixture"+[char]10) -and $_.right.content -ceq ("right fixture"+[char]10)
            })
            if (-not $matches.Count) { throw 'Text pair not restored' }
            if ($Stage -in @('binary','batch')) {
                $binary = @($state.sessions | Where-Object { $_.kind -eq 'binary' -and $_.assetSources.left.name -eq 'left.bin' -and $_.assetSources.right.name -eq 'right.bin' })
                if (-not $binary.Count) { throw 'Binary pair not forwarded' }
            }
            if ($Stage -eq 'batch') {
                $batch = @($state.sessions | Where-Object { $_.kind -eq 'batch' -and $_.batchItems[0].id -eq 'fixture' })
                if (-not $batch.Count) { throw 'Batch not loaded' }
                $task = $batch[0].batchItems[0]
                $leftPath = Normalize-FilePath $task.left
                $rightPath = Normalize-FilePath $task.right
                if ($leftPath -ne (Normalize-FilePath (Join-Path $files 'left notes.txt')) -or $rightPath -ne (Normalize-FilePath (Join-Path $files 'right notes.txt'))) {
                    throw "Manifest relative paths not resolved: left=$($task.left), right=$($task.right)"
                }
                if ([IO.File]::ReadAllText($leftPath) -cne ("left fixture"+[char]10) -or [IO.File]::ReadAllText($rightPath) -cne ("right fixture"+[char]10)) { throw 'Resolved paths do not contain expected fixture bytes' }
                Write-Output 'Manifest resolved paths exist and contain original data.'
            }
            Write-Output "Installed NSIS: $Stage passed"
            return
        } catch { $lastError = $_.Exception.Message; Start-Sleep -Milliseconds 700 }
    }
    if (Test-Path -LiteralPath $workspace) {
        $state = Get-Content -LiteralPath $workspace -Raw | ConvertFrom-Json
        Write-Output ('Workspace kinds: ' + (($state.sessions | ForEach-Object { $_.kind }) -join ', '))
    }
    throw "Timed out waiting for $Stage. Last check: $lastError"
}
function Forward-Paths([string]$Arguments) {
    $secondary = Start-Process -FilePath $exe -WorkingDirectory $files -ArgumentList $Arguments -PassThru
    try {
        if (-not $secondary.WaitForExit(25000)) { throw 'Second instance did not exit after forwarding' }
        if ($secondary.ExitCode -ne 0) { throw "Second instance failed: $($secondary.ExitCode)" }
    } finally {
        if (-not $secondary.HasExited) { $secondary.Kill(); $secondary.WaitForExit() }
        $secondary.Dispose()
    }
}
try {
    New-Item -ItemType Directory -Path $files -Force | Out-Null
    $encoding = [Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText((Join-Path $files 'left notes.txt'),"left fixture"+[char]10,$encoding)
    [IO.File]::WriteAllText((Join-Path $files 'right notes.txt'),"right fixture"+[char]10,$encoding)
    [IO.File]::WriteAllBytes((Join-Path $files 'left.bin'),[byte[]]@(0,1,2))
    [IO.File]::WriteAllBytes((Join-Path $files 'right.bin'),[byte[]]@(0,1,3))
    [IO.File]::WriteAllText((Join-Path $files 'jobs.diffexbatch'),'{"version":1,"tasks":[{"id":"fixture","kind":"text","left":"left notes.txt","right":"right notes.txt"}]}',$encoding)
    $installers = @(Get-ChildItem -LiteralPath $PackageDirectory -Recurse -File -Filter '*setup.exe')
    if ($installers.Count -ne 1) { throw 'Expected one NSIS installer' }
    $setup = Start-Process -FilePath $installers[0].FullName -ArgumentList "/S /D=$install" -PassThru -Wait
    if ($setup.ExitCode -ne 0) { throw "Installer failed: $($setup.ExitCode)" }
    $exe = @(Get-ChildItem -LiteralPath $install -Recurse -File | Where-Object { $_.Name -in @('diff-ex.exe','EX Diff.exe','Diff EX.exe') })[0].FullName
    if (-not $exe) { throw 'Installed executable not found' }
    Write-Output "Installed: $exe"
    $primary = Start-Process -FilePath $exe -WorkingDirectory $files -ArgumentList '--compare -- "left notes.txt" "right notes.txt"' -PassThru
    Wait-Workspace 'text'
    Forward-Paths '--compare -- left.bin right.bin'
    Wait-Workspace 'binary'
    Forward-Paths 'jobs.diffexbatch'
    Wait-Workspace 'batch'
    $association = [Microsoft.Win32.Registry]::ClassesRoot.OpenSubKey('.diffexbatch')
    if (-not $association) { throw 'Manifest file association missing' }
    $association.Dispose()
    # Verify the opt-in menu's actual HKCU entries and removal.
    & $menu -Action Install -Executable $exe
    $menuInstalled = $true
    foreach ($keyPath in $menuKeys) {
        $key = $registry.OpenSubKey($keyPath)
        if (-not $key) { throw "Missing menu: $keyPath" }
        try {
            if ($key.GetValue('DiffEXOwner') -ne 'DiffEX.ContextMenu.v1') { throw 'Wrong ownership marker' }
            $command = $key.OpenSubKey('command')
            if (-not $command) { throw 'Missing menu command' }
            try {
                if ($command.GetValue('') -ne ('"'+$exe+'" --compare -- "%1"')) { throw 'Menu command quoting mismatch' }
            } finally { $command.Dispose() }
        } finally { $key.Dispose() }
    }
    & $menu -Action Uninstall
    $menuInstalled = $false
    foreach ($keyPath in $menuKeys) {
        $key = $registry.OpenSubKey($keyPath)
        if ($key) { $key.Dispose(); throw "Menu was not removed: $keyPath" }
    }
    Write-Output 'Installed NSIS: association and Explorer menu install/uninstall passed.'
} finally {
    if ($primary) {
        if (-not $primary.HasExited) { $primary.Kill(); $primary.WaitForExit() }
        $primary.Dispose()
    }
    if ($menuInstalled) { & $menu -Action Uninstall }
    # Runner is disposable; do not touch unrelated installed apps or user data.
}
