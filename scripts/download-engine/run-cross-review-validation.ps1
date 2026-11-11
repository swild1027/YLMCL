param(
    [Parameter(Mandatory)][string]$HarnessPath,
    [Parameter(Mandatory)][string]$NewOutputDirectory,
    [ValidateRange(1, 1000)][int]$Rounds = 20
)
$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $HarnessPath).Path
if (Test-Path -LiteralPath $NewOutputDirectory) { throw 'NewOutputDirectory must not exist' }
$output = (New-Item -ItemType Directory -Path $NewOutputDirectory).FullName
$runTemp = (New-Item -ItemType Directory -Path (Join-Path $output 'generated-temp')).FullName
$previousTemp = $env:TEMP
$previousTmp = $env:TMP
try {
    # Keep generated fixtures in an explicit workspace directory, independent of
    # the host's system TEMP permissions. TempDir cleans each completed case.
    $env:TEMP = $runTemp
    $env:TMP = $runTemp
    foreach ($suite in @('adaptive', 'queue', 'network', 'sidecars', 'inventory')) {
        & $binary $suite $Rounds > (Join-Path $output "$suite.jsonl") 2> (Join-Path $output "$suite.stderr")
        if ($LASTEXITCODE -ne 0) { throw "$suite failed with exit code $LASTEXITCODE; inspect its stderr" }
        Write-Output "completed $suite"
    }
} finally {
    $env:TEMP = $previousTemp
    $env:TMP = $previousTmp
}
