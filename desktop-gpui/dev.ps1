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
    if ($Action -in 'build','run') {
        # Match the desktop workspace's actual Cargo output directory, even
        # when the developer environment relocates it.
        $metadata = & cargo metadata --format-version 1 --no-deps --locked
        if ($LASTEXITCODE -ne 0) { throw 'Cannot determine desktop build directory.' }
        $targetDir = ($metadata | ConvertFrom-Json).target_directory
        $helper = @('+1.100.0', 'build', '--locked', '--manifest-path', '../Cargo.toml',
                    '--target-dir', $targetDir, '-p', 'ylmcl-session', '--bin', 'ylmcl-session-supervisor')
        if ($Release) { $helper += '--release' }
        & cargo @helper
        if ($LASTEXITCODE -ne 0) { throw 'Session supervisor build failed.' }
    }
    $arguments = @($Action, '--locked')
    if ($Action -eq 'clippy') { $arguments += '--all-targets' }
    if ($Release) { $arguments += '--release' }
    if ($AppArgs.Count) { $arguments += '--'; $arguments += $AppArgs }
    & cargo @arguments
    $status = $LASTEXITCODE
} finally { Pop-Location }
exit $status
