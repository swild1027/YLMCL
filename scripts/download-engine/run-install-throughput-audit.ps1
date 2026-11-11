param(
    [Parameter(Mandatory)][string]$SourceTree,
    [Parameter(Mandatory)][string]$NewScratch,
    [string]$BuildTarget = 'C:/yl-install-audit'
)
$ErrorActionPreference = 'Stop'
$tree = (Resolve-Path -LiteralPath $SourceTree).Path.Replace('\', '/')
if (Test-Path -LiteralPath $NewScratch) { throw 'NewScratch must not exist' }
$root = (New-Item -ItemType Directory -Path $NewScratch).FullName
$source = Join-Path $root 'src'
New-Item -ItemType Directory -Path $source | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-throughput-audit.rs') -Destination (Join-Path $source 'main.rs')
$dependencies = @('core', 'storage', 'download', 'orchestrator') | ForEach-Object {
    'ylmcl-' + $_ + ' = { path = "' + $tree + '/crates/ylmcl-' + $_ + '" }'
}
$manifest = @(
    '[package]', 'name="ylmcl-install-audit"', 'version="0.1.0"', 'edition="2021"',
    '[workspace]', '[dependencies]'
) + $dependencies + @(
    'tokio={version="1",features=["full"]}', 'tempfile="3"', 'serde_json="1"'
)
$manifest | Set-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Encoding utf8
$env:YLMCL_BENCH_HELPERS = Join-Path $tree 'crates/ylmcl-orchestrator/tests/install_orchestrator.rs'
$env:CARGO_TARGET_DIR = $BuildTarget
cargo generate-lockfile --manifest-path (Join-Path $root 'Cargo.toml') --offline
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --release --manifest-path (Join-Path $root 'Cargo.toml') --locked --offline
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Copy-Item -LiteralPath (Join-Path $BuildTarget 'release/ylmcl-install-audit.exe') -Destination (Join-Path $root 'audit.exe')
& (Join-Path $root 'audit.exe')
exit $LASTEXITCODE
