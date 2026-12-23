#Requires -Version 7
[CmdletBinding()]
param(
    [string[]] $DataDirectory = @(),
    [string] $OutputRoot = (Join-Path $PSScriptRoot '../../../lab/diagnostics/captures')
)
$ErrorActionPreference = 'Stop'

# Read only bounded application-owned diagnostics. No game trees, session console,
# raw commands, credentials, account identity, or download URLs leave the profile.
function Read-DiagnosticJson([string]$Path) {
    $item = Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
    if (!$item -or $item.PSIsContainer -or $item.Length -gt 8MB -or
        ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return }
    try { Get-Content -LiteralPath $item.FullName -Raw | ConvertFrom-Json -AsHashtable -Depth 40 }
    catch { return }
}

function Recent-DiagnosticFiles([string]$Directory, [int]$Limit) {
    $item = Get-Item -LiteralPath $Directory -ErrorAction SilentlyContinue
    if (!$item -or !$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { return }
    Get-ChildItem -LiteralPath $item.FullName -File -Filter '*.json' |
        Sort-Object LastWriteTimeUtc -Descending | Select-Object -First $Limit
}

$processes = if ($DataDirectory.Count) { @() } else { @(Get-CimInstance Win32_Process -Filter "Name='YLMCL.exe' OR Name='ylmcl-gpui.exe'" | ForEach-Object {
    # Match the launcher's supported forms without retaining the command line.
    $match = [regex]::Match($_.CommandLine, '(?:^|\s)(?:"--data-dir=([^"]+)"|--data-dir="([^"]+)"|--data-dir\s+"([^"]+)"|--data-dir[=\s]+([^"\s]+))')
    $root = if ($match.Success) {
        ($match.Groups | Select-Object -Skip 1 | Where-Object Success | Select-Object -First 1).Value
    } else {
        $folder = Split-Path -Parent $_.ExecutablePath
        if (Test-Path -LiteralPath (Join-Path $folder 'ylmcl-preview-profile.txt')) {
            Join-Path $folder 'preview-data'
        } else { Join-Path $env:LOCALAPPDATA 'YLMCL' }
    }
    [ordered]@{ pid = $_.ProcessId; executable = $_.ExecutablePath; data_directory = $root }
}) }
$processes = @($processes | Where-Object { $_ })
$paths = @($DataDirectory + @($processes | ForEach-Object { $_.data_directory }) |
    Where-Object { $_ } | ForEach-Object {
        (Resolve-Path -LiteralPath $_ -ErrorAction SilentlyContinue).Path
    } | Sort-Object -Unique)
if (!$paths.Count) { throw '没有找到可收集的资料目录。请先打开目标启动器，或传入 -DataDirectory。' }

$profiles = @(foreach ($root in $paths) {
    $startupFile = Join-Path $root 'logs/launcher.log'
    $startupItem = Get-Item -LiteralPath $startupFile -ErrorAction SilentlyContinue
    $startup = if ($startupItem -and !$startupItem.PSIsContainer -and
        !($startupItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        @(Get-Content -LiteralPath $startupFile -Tail 50 |
            Where-Object { $_ -match '^\d+ desktop [\w.+-]+ started; pid=\d+$' })
    }
    $tasks = @(foreach ($file in (Recent-DiagnosticFiles (Join-Path $root 'acquisition/tasks') 50)) {
        $record = Read-DiagnosticJson $file.FullName
        if ($record.facts) {
            $f = $record.facts
            $title = if ([string]$f.title -match '(?i)https?://|\b(?:access_token|refresh_token|x-api-key)\b') {
                '链接任务（名称未收录）'
            } else { $f.title }
            [ordered]@{
                title = $title; task_id = $f.task_id; instance_id = $f.instance_id
                kind = $f.kind; state = $f.state; phase = $f.phase; error_code = $f.error.code
                updated_unix_ms = $f.updated_unix_ms; record = $file.Name
            }
        }
    })
    $launches = @(foreach ($file in (Recent-DiagnosticFiles (Join-Path $root 'launch-history') 24)) {
        $rows = @(Read-DiagnosticJson $file.FullName)
        foreach ($row in ($rows | Select-Object -Last 5)) {
            if ($row.id) {
                [ordered]@{
                    attempt_id = $row.id; instance_id = $row.instance_id
                    started_unix_ms = $row.started_unix_ms; error_code = $row.error.code
                    stages = @($row.observations | ForEach-Object { $_.stage }); record = $file.Name
                }
            }
        }
    })
    $pools = Read-DiagnosticJson (Join-Path $root 'version-pools.json')
    [ordered]@{
        data_directory = $root
        registered_pools = @($pools.roots | Where-Object { $_ }).Count
        excluded_roots = @($pools.excluded_roots | Where-Object { $_ }).Count
        startup = @($startup | Where-Object { $_ }); download_tasks = $tasks; launch_attempts = $launches
    }
})
$directory = Join-Path ([IO.Path]::GetFullPath($OutputRoot)) ((Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0,8))
New-Item -ItemType Directory -Path $directory -Force | Out-Null
$dest = Join-Path $directory 'capture.json'
[ordered]@{ captured_at = (Get-Date -Format o); processes = $processes; profiles = $profiles } |
    ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $dest -Encoding utf8
Write-Output $dest
