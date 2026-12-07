[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Destination,
    [string]$Revision = 'HEAD'
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath
$requested = [IO.Path]::GetFullPath($Destination, (Get-Location).ProviderPath)
$parent = (Resolve-Path -LiteralPath (Split-Path -Parent $requested)).ProviderPath
$out = Join-Path $parent (Split-Path -Leaf $requested)
$relative = [IO.Path]::GetRelativePath($repo, $out)
if ((Test-Path -LiteralPath $out) -or $relative -eq '.' -or
    !([IO.Path]::IsPathRooted($relative) -or ($relative -split '[/\\]')[0] -eq '..')) {
    throw 'Destination must be a new directory outside the source worktree.'
}
$commit = & git -C $repo rev-parse --verify --end-of-options "${Revision}^{commit}"
if ($LASTEXITCODE -ne 0) { throw 'Could not resolve a source commit.' }
$uiImages = @(& git -C $repo -c core.quotePath=false ls-tree -r --name-only $commit -- frontend/src/assets frontend/public frontend/src-tauri/icons |
    Where-Object { $_ -match '\.(png|webp|jpe?g|gif|ico|svg|avif)$' })
if ($LASTEXITCODE -ne 0 -or !$uiImages.Count) { throw 'Could not enumerate committed UI images.' }

# Use attributes from the commit, not the working tree. The ZIP is disposable;
# the new directory is the reviewable payload and is never overwritten.
$zip = Join-Path $parent ('.ylmcl-source-' + [guid]::NewGuid() + '.zip')
try {
    & git -C $repo archive --format=zip "--output=$zip" $commit
    if ($LASTEXITCODE -ne 0) { throw 'Git source archive failed.' }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $files = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        foreach ($entry in $archive.Entries) {
            if (!$entry.Name) { continue }
            $name = $entry.FullName
            $embeddedAdapter = $name -ceq 'server-adapters/jvm/YLMCL-Capture.jar'
            if (!$files.Add($name) -or $name -match '(?i)(^|/)(\.git|target|dist|node_modules)(/|$)|^fixtures/m4/fabulously-optimized-5\.4\.1\.mrpack$|\.(exe|dll|pfx|pem|key)$' -or
                (!$embeddedAdapter -and $name -match '\.jar$')) {
                throw "Unexpected or duplicate archive entry: $name"
            }
        }
        foreach ($required in @('Cargo.toml','Cargo.lock','frontend/pnpm-lock.yaml',
                'desktop-gpui/examples/ui-replay.rs','desktop-gpui/src/replay/agent.rs',
                'scripts/gpui/agent-client.mjs','docs/GPUI-UI-REPLAY.md','docs/WORKSPACE.md',
                'frontend/src/assets/covers/Grass.png','frontend/src/assets/covers/command_block.png',
                'frontend/src/assets/taiga-valley.webp','frontend/public/minecraft/steve.png',
                'server-adapters/jvm/YLMCL-Capture.jar') + $uiImages) {
            if (!$files.Contains($required)) { throw "Required path missing from source archive: $required" }
        }
    } finally { $archive.Dispose() }
    [IO.Compression.ZipFile]::ExtractToDirectory($zip, $out)
    [pscustomobject]@{ commit=$commit; files=$files.Count; uiImages=$uiImages.Count; destination=$out } | ConvertTo-Json -Compress
} finally {
    if (Test-Path -LiteralPath $zip -PathType Leaf) { Remove-Item -LiteralPath $zip -Force }
}
