# Optional per-user Explorer context menu. Does not change file defaults.
[CmdletBinding()]
param(
  [Parameter(Mandatory=$true)][ValidateSet('Install','Uninstall')][string]$Action,
  [string]$Executable
)
$ErrorActionPreference = 'Stop'
$marker = 'DiffEX.ContextMenu.v1'
$keys = @('Software\Classes\*\shell\DiffEXCompare','Software\Classes\Directory\shell\DiffEXCompare')
$root = [Microsoft.Win32.Registry]::CurrentUser
if ($Action -eq 'Install') {
  if (-not $Executable) { throw 'Pass -Executable with the full path to diff-ex.exe.' }
  $exe = (Resolve-Path -LiteralPath $Executable).ProviderPath
  if (-not (Test-Path -LiteralPath $exe -PathType Leaf) -or [IO.Path]::GetExtension($exe) -ne '.exe' -or $exe.Contains('"') -or $exe.Contains('%')) { throw 'Choose a valid local Diff EX executable.' }
  foreach ($path in $keys) {
    $existing = $root.OpenSubKey($path)
    if ($existing) {
      try { if ($existing.GetValue('DiffEXOwner') -ne $marker) { throw "Refusing to replace an unrelated menu: $path" } }
      finally { $existing.Dispose() }
    }
  }
  foreach ($path in $keys) {
    $key = $root.CreateSubKey($path)
    try {
      $key.SetValue('', 'Compare with Diff EX')
      $key.SetValue('DiffEXOwner', $marker)
      $key.SetValue('Icon', ('"' + $exe + '",0'))
      $key.SetValue('MultiSelectModel', 'Single')
      $command = $key.CreateSubKey('command')
      try { $command.SetValue('', ('"' + $exe + '" --compare -- "%1"')) }
      finally { $command.Dispose() }
    } finally { $key.Dispose() }
  }
  Write-Output 'Installed for the current user. Select a file/folder, then open its counterpart in Diff EX.'
} else {
  foreach ($path in $keys) {
    $existing = $root.OpenSubKey($path)
    if ($existing) {
      try { $owned = $existing.GetValue('DiffEXOwner') -eq $marker }
      finally { $existing.Dispose() }
      if ($owned) { $root.DeleteSubKeyTree($path, $false) }
    }
  }
  Write-Output 'Removed Diff EX Explorer context menus owned by this script.'
}
