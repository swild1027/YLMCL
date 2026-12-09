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
# Check the minidump container and its exception stream, not process memory.
function Test-ExceptionMinidump([string]$Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        $stream = $reader.BaseStream
        if ($stream.Length -lt 32 -or $reader.ReadUInt32() -ne 0x504d444d) { return $false }
        $stream.Position = 8
        $count = $reader.ReadUInt32()
        $directory = $reader.ReadUInt32()
        if ($directory -lt 32 -or ([long]$directory + 12L * $count) -gt $stream.Length) { return $false }
        $stream.Position = $directory
        $exception = $false
        for ($i = 0; $i -lt $count; $i++) {
            $kind = $reader.ReadUInt32()
            $size = $reader.ReadUInt32()
            $offset = $reader.ReadUInt32()
            if ([long]$offset + $size -gt $stream.Length) { return $false }
            if ($kind -eq 6 -and $size -gt 0) { $exception = $true }
        }
        return $exception
    } finally {
        $reader.Dispose()
    }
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
    $files = @(Get-ChildItem -LiteralPath $outPath -File -Filter '*.dmp')
    $dumps = @($files | Where-Object { Test-ExceptionMinidump $_.FullName })
    if ($dumps.Count -gt 0) {
        if ($result -ne 0) { Write-Warning "ProcDump exited with code $result after writing an exception minidump." }
        $dumps | Select-Object FullName, Length
    } elseif ($result -ne 0 -or $files.Count -gt 0) {
        throw "No valid exception minidump was captured (ProcDump result: $result). Inspect the retained output."
    } else {
        Write-Output 'No dump was produced; this is not evidence of a reproduced crash.'
    }
} finally {
    $subject.Dispose()
}
