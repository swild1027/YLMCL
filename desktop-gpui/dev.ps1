[CmdletBinding()]
param(
    [ValidateSet('build','check','test','run','clippy')][string]$Action = 'build',
    [switch]$Release,
    [string[]]$AppArgs = @()
)
$ErrorActionPreference = 'Stop'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'Windows x64 MSVC toolchain is required.' }
Import-Module (Join-Path $vs 'Common7/Tools/Microsoft.VisualStudio.DevShell.dll')
Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64' | Out-Null
if (!(Get-Command cmake -ErrorAction SilentlyContinue)) {
    $env:Path = "$vs\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin;$env:Path"
}
Push-Location -LiteralPath $PSScriptRoot
try {
    $arguments = @($Action, '--locked')
    if ($Action -eq 'clippy') { $arguments += '--all-targets' }
    if ($Release) { $arguments += '--release' }
    if ($AppArgs.Count) { $arguments += '--'; $arguments += $AppArgs }
    & cargo @arguments
    $status = $LASTEXITCODE
} finally { Pop-Location }
exit $status
