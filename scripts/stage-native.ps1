# Stage one executable for an integrity comparison. A product build uses the paired release scripts.
# No ACL changes, elevation, overlay changes, dependency installs or execution.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$SourceExe,
    [string]$DestinationRoot = (Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'YLMCL\dev-builds')
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Requires Windows PowerShell or PowerShell 7 on Windows.' }
if (-not ('Ylmcl.DevTools.WindowsIntegrity' -as [type])) {
    Add-Type -Path (Join-Path $PSScriptRoot 'windows-integrity.cs')
}
$source = (Resolve-Path -LiteralPath $SourceExe).Path
if (-not (Test-Path -LiteralPath $source -PathType Leaf) -or [IO.Path]::GetExtension($source) -ine '.exe') {
    throw 'SourceExe must name the exact native executable to validate.'
}
$repoRoot = [IO.Path]::GetFullPath((Split-Path $PSScriptRoot -Parent))
$destinationRootPath = [IO.Path]::GetFullPath($DestinationRoot)
if ($destinationRootPath -ieq $repoRoot -or $destinationRootPath.StartsWith($repoRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Acceptance output must be outside this development workspace; source permissions are preserved.'
}
$processRid = [Ylmcl.DevTools.WindowsIntegrity]::ProcessRid()
if ($processRid -lt 8192) { throw 'Staging itself is running at Low integrity. Use an ordinary user PowerShell; administrator rights are not required.' }
$sourceRid = [Ylmcl.DevTools.WindowsIntegrity]::FileRid($source)
$hash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant()
$destination = Join-Path $destinationRootPath $hash
$null = New-Item -ItemType Directory -Path $destination -Force
$directoryRid = [Ylmcl.DevTools.WindowsIntegrity]::FileRid($destination)
if ($null -ne $directoryRid -and $directoryRid -lt 8192) { throw 'Destination inherits Low integrity too. Select a normal user build directory; no labels were changed.' }
$exe = Join-Path $destination ([IO.Path]::GetFileName($source))
if (-not (Test-Path -LiteralPath $exe)) {
    # Copy bytes, not the source workspace's security metadata. CreateNew never
    # replaces an existing artifact or a running application.
    $inputFile = [IO.File]::OpenRead($source)
    try {
        $outputFile = [IO.File]::Open($exe, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
        try { $inputFile.CopyTo($outputFile); $outputFile.Flush($true) } finally { $outputFile.Dispose() }
    } finally { $inputFile.Dispose() }
}
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -ne $hash) {
    throw 'Staged hash differs; output is not accepted. Existing files were not replaced.'
}
$stagedRid = [Ylmcl.DevTools.WindowsIntegrity]::FileRid($exe)
if ($null -ne $stagedRid -and $stagedRid -lt 8192) { throw 'Staged executable is Low integrity; do not count it as ordinary desktop acceptance.' }
$report = [ordered]@{
    schema_version = 1
    executable = $exe
    sha256 = $hash
    source_integrity_rid = $sourceRid
    staged_integrity_rid = $stagedRid
    staging_process_integrity_rid = $processRid
    note = 'No explicit file label normally means Medium; actual runtime integrity must also be measured. No executable was launched.'
}
$report | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $destination 'staging.json') -Encoding utf8
$report | ConvertTo-Json
