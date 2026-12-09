# Capture one unhandled exception from an already running, isolated test EXE.
# Does not install a debugger, change WER, or upload the local dump.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1, 2147483647)][int]$ProcessId,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$ProcDump,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'This diagnostic is for Windows.' }
$exePath = (Resolve-Path -LiteralPath $Exe).ProviderPath
$toolPath = (Resolve-Path -LiteralPath $ProcDump).ProviderPath
$outPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $outPath) { throw 'Choose a new output directory.' }
if (!(Test-Path -LiteralPath $exePath -PathType Leaf) -or
    !(Test-Path -LiteralPath $toolPath -PathType Leaf) -or
    (Split-Path -Leaf $toolPath) -notmatch '^procdump(?:64|64a)?\.exe$') {
    throw 'Pass a test executable and the original Sysinternals ProcDump executable.'
}
$signature = Get-AuthenticodeSignature -LiteralPath $toolPath
if ($signature.Status -ne 'Valid' -or
    $signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)CN=Microsoft Corporation(?:,|$)') {
    throw 'ProcDump must be signed by Microsoft.'
}
$subject = Get-Process -Id $ProcessId
try {
    # Keep the exact process object open during attachment; never locate a
    # process by its name, and never attach to an executable at another path.
    [void]$subject.Handle
    if ($subject.HasExited -or
        ![StringComparer]::OrdinalIgnoreCase.Equals($subject.Path, $exePath)) {
        throw 'The process does not match the supplied test EXE.'
    }
    $started = $subject.StartTime.ToUniversalTime().ToString('o')
    [void](New-Item -ItemType Directory -Path $outPath)
    [ordered]@{
        pid = $ProcessId
        processStartedUtc = $started
        exe = $exePath
        exeSha256 = (Get-FileHash -LiteralPath $exePath).Hash
        procDumpSha256 = (Get-FileHash -LiteralPath $toolPath).Hash
        kind = 'unhandled-exception-minidump'
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $outPath 'target.json') -Encoding utf8NoBOM

    # Wait for ProcDump to confirm monitoring before beginning the gesture.
    # For cancellation, use ProcDump's documented Ctrl+C in this console.
    if ($subject.HasExited) { throw 'The test process exited before attachment.' }
    & $toolPath -mm -e -n 1 $ProcessId $outPath
    $result = $LASTEXITCODE
    if ($result -ne 0) { throw "ProcDump exited with code $result." }
    $dumps = @(Get-ChildItem -LiteralPath $outPath -File -Filter '*.dmp')
    if ($dumps.Count -eq 0) {
        Write-Output 'No dump was produced; this is not evidence of a reproduced crash.'
    } else {
        $dumps | Select-Object FullName, Length
    }
} finally {
    $subject.Dispose()
}
