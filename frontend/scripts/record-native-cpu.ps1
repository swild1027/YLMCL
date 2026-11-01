[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateRange(1, 2147483647)]
    [int]$LauncherPid,
    [ValidateRange(10, 60)]
    [int]$Seconds = 20
)
$ErrorActionPreference = 'Stop'

# Diagnostic only. Never launches a window, elevates itself, or changes policy.
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'CPU stack recording requires an administrator PowerShell. No recording was started; no policy was changed.'
}
$launcher = Get-Process -Id $LauncherPid -ErrorAction Stop
if ($launcher.ProcessName -notmatch '^ylmcl') {
    throw 'LauncherPid must identify an existing YLMCL process.'
}
$executable = $launcher.Path
$started = $launcher.StartTime.ToUniversalTime().ToString('o')
$wpr = Join-Path $env:WINDIR 'System32/wpr.exe'
if (-not (Test-Path -LiteralPath $wpr)) { throw 'Windows Performance Recorder is unavailable.' }
$workspace = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$runId = [guid]::NewGuid().ToString('N')
$directory = Join-Path $workspace ('target/m1-final-cli/cpu-traces/' + $runId)
[void](New-Item -ItemType Directory -Path $directory)
$trace = Join-Path $directory 'cpu.etl'
$sessionName = 'YLMCL-CPU-' + $runId
$metadata = [ordered]@{
    launcher_pid = $LauncherPid
    launcher_started_utc = $started
    executable = $executable
    exe_sha256 = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash.ToLowerInvariant()
    requested_seconds = $Seconds
    session = $sessionName
    started_utc = [DateTime]::UtcNow.ToString('o')
    status = 'not_started'
    limitation = 'CPU ETW includes system-wide process/thread/module metadata. Local only; do not publish raw ETL. Not an idle-budget or interactive-startup measurement.'
}
$startedRecording = $false
try {
    # A unique named instance keeps start/stop away from other WPR sessions.
    & $wpr -start CPU -filemode -recordtempto $directory -instancename $sessionName
    if ($LASTEXITCODE -ne 0) { throw "WPR start failed: $LASTEXITCODE. No stop/cancel was sent to other sessions." }
    $startedRecording = $true
    $metadata.status = 'recording'
    Write-Host "Recording CPU for $Seconds seconds. Keep YLMCL idle; no window input is performed."
    Start-Sleep -Seconds $Seconds
}
finally {
    if ($startedRecording) {
        & $wpr -stop $trace -instancename $sessionName
        if ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath $trace)) {
            $metadata.status = 'recorded'
        } else {
            $metadata.status = 'stop_failed'
            Write-Warning "Stop failed. Inspect only this named session: wpr -status -instancename $sessionName"
        }
    }
    $metadata.ended_utc = [DateTime]::UtcNow.ToString('o')
    $metadata | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $directory 'recording.json') -Encoding UTF8
    Write-Host "Local evidence: $directory"
}
if ($metadata.status -ne 'recorded') { throw 'CPU recording did not complete; see recording.json.' }
