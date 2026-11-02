# Explicit, repeatable local configuration. No downloads, installs or PATH changes.
[CmdletBinding()]
param(
    [string]$BashPath,
    [switch]$ConfigureKimi,
    [switch]$ConfigureRepository,
    [switch]$ConfigureHooks
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This helper requires PowerShell 7 on Windows.' }
$repoRoot = Split-Path -Parent $PSScriptRoot
if ($ConfigureRepository) {
    & git -C $repoRoot rev-parse --show-toplevel | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'Cannot locate repository Git working tree.' }
    foreach ($entry in @(@('pull.ff', 'only'), @('push.default', 'simple'), @('fetch.prune', 'true'))) {
        & git -C $repoRoot config --local $entry[0] $entry[1]
        if ($LASTEXITCODE -ne 0) { throw "Cannot configure $($entry[0])" }
    }
    Write-Output 'Repository-only Git defaults configured.'
}
if (-not $BashPath) {
    $candidates = @(
        $env:KIMI_SHELL_PATH,
        [Environment]::GetEnvironmentVariable('KIMI_SHELL_PATH', 'User'),
        "$env:ProgramFiles\Git\bin\bash.exe",
        "$env:LOCALAPPDATA\Programs\Git\bin\bash.exe",
        "$env:LOCALAPPDATA\Programs\YLMCL-DevTools\PortableGit\bin\bash.exe"
    )
    $BashPath = $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
}
if (-not $BashPath) {
    if ($ConfigureKimi) { throw 'Git Bash missing. Install Git for Windows, then rerun with -BashPath.' }
    Write-Warning 'Git Bash not found; repository Git commands do not require Bash. See docs/GIT-WORKFLOW.md.'
    return
}
$resolvedBash = (Resolve-Path -LiteralPath $BashPath).Path
if ([IO.Path]::GetFileName($resolvedBash) -ine 'bash.exe') { throw 'BashPath must point to bash.exe.' }
$bashResult = & $resolvedBash --noprofile --norc -c 'printf bash-ready'
if ($LASTEXITCODE -ne 0 -or $bashResult -ne 'bash-ready') { throw 'Bash smoke check failed; environment unchanged.' }
Write-Output "Git Bash verified: $resolvedBash"
if ($ConfigureKimi) {
    [Environment]::SetEnvironmentVariable('KIMI_SHELL_PATH', $resolvedBash, 'User')
    $env:KIMI_SHELL_PATH = $resolvedBash
    Write-Output 'KIMI_SHELL_PATH configured for current Windows user. Restart the Kimi host application.'
}
if ($ConfigureHooks) {
    $existingHooks = & git -C $repoRoot config --get core.hooksPath
    if ($LASTEXITCODE -notin @(0, 1)) { throw 'Cannot read current hooks configuration.' }
    if ($existingHooks -and $existingHooks -ne 'scripts/git-hooks') {
        throw 'Existing custom hooks found; integrate manually instead of overwriting.'
    }
    if (-not (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'git-hooks/pre-commit'))) {
        throw 'Repository pre-commit hook missing.'
    }
    & git -C $repoRoot config --local core.hooksPath scripts/git-hooks
    if ($LASTEXITCODE -ne 0) { throw 'Cannot configure repository hooks.' }
    Write-Output 'Repository-only pre-commit hook configured (read-only index checks).'
}
