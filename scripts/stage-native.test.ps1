# Integration checks: no compiler, downloaded packages, elevation or exe launch.
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows-only acceptance staging checks.' }
$testParent = [IO.Path]::GetTempPath().TrimEnd([IO.Path]::DirectorySeparatorChar)
$testRoot = Join-Path $testParent ([Guid]::NewGuid().ToString('N'))
$script = Join-Path $PSScriptRoot 'stage-native.ps1'
$source = (Get-Process -Id $PID).Path
$originalHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
function Assert-That([bool]$condition, [string]$message) { if (-not $condition) { throw $message } }
try {
    $first = (& $script -SourceExe $source -DestinationRoot $testRoot | ConvertFrom-Json)
    Assert-That ([IO.Path]::GetFileName($first.executable) -eq [IO.Path]::GetFileName($source)) 'Source program name changed'
    $sourceRid = [Ylmcl.DevTools.WindowsIntegrity]::FileRid($source)
    $second = (& $script -SourceExe $source -DestinationRoot $testRoot | ConvertFrom-Json)
    Assert-That ($first.executable -eq $second.executable) 'Staging is not idempotent'
    Assert-That ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -eq $originalHash) 'Source bytes changed'
    Assert-That ([Ylmcl.DevTools.WindowsIntegrity]::FileRid($source) -eq $sourceRid) 'Source label changed'
    Write-Output 'PASS idempotent byte-identical staging without modifying source'

    $rejected = $false
    try { & $script -SourceExe $source -DestinationRoot (Join-Path $PSScriptRoot '../target/rejected-native-stage') | Out-Null }
    catch { $rejected = $true }
    Assert-That $rejected 'Workspace destination was not rejected'
    Assert-That (-not (Test-Path -LiteralPath (Join-Path $PSScriptRoot '../target/rejected-native-stage'))) 'Rejected destination was created'
    Write-Output 'PASS development-workspace destination rejected before writing'

    [IO.File]::WriteAllBytes($first.executable, [byte[]]@(1, 2, 3))
    $rejected = $false
    try { & $script -SourceExe $source -DestinationRoot $testRoot | Out-Null }
    catch { $rejected = $true }
    Assert-That $rejected 'Modified artifact was accepted'
    Assert-That ((Get-Item -LiteralPath $first.executable).Length -eq 3) 'Modified artifact was overwritten'
    Write-Output 'PASS mismatched existing artifact rejected without replacement'
    Write-Output 'Staging checks: 3 passed / 0 failed'
} finally {
    $resolvedRoot = [IO.Path]::GetFullPath($testRoot)
    Assert-That ([IO.Path]::GetDirectoryName($resolvedRoot) -eq [IO.Path]::GetFullPath($testParent)) 'Unsafe cleanup target'
    if (Test-Path -LiteralPath $resolvedRoot) { Remove-Item -LiteralPath $resolvedRoot -Recurse -Force }
}
