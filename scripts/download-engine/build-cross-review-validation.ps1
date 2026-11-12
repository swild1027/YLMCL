param(
    [Parameter(Mandatory)][string]$NewScratch,
    [Parameter(Mandatory)][string]$BuildTarget,
    [string]$SourceTree
)
$ErrorActionPreference = 'Stop'
$tree = if ($SourceTree) { (Resolve-Path -LiteralPath $SourceTree).Path.Replace('\', '/') } else { (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path.Replace('\', '/') }
if (Test-Path -LiteralPath $NewScratch) { throw 'NewScratch must not exist' }
$root = (New-Item -ItemType Directory -Path $NewScratch).FullName
$source = Join-Path $root 'src'
New-Item -ItemType Directory -Path $source | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'cross-review-validation.rs') -Destination (Join-Path $source 'main.rs')
$adaptivePath = $tree + '/crates/ylmcl-download/src/adaptive.rs'
('#[path="' + $adaptivePath + '"] mod adaptive;') | Set-Content -LiteralPath (Join-Path $source 'real-modules.rs') -Encoding utf8
$dependencies = @('core', 'storage', 'download', 'orchestrator') | ForEach-Object {
    'ylmcl-' + $_ + ' = { path = "' + $tree + '/crates/ylmcl-' + $_ + '" }'
}
$manifest = @('[package]', 'name="ylmcl-cross-review-validation"', 'version="0.1.0"', 'edition="2021"', '[workspace]', '[dependencies]') + $dependencies + @(
    'tokio={version="1",features=["fs","io-util","sync","time","rt-multi-thread","macros","net","process"]}', 'tempfile="3"', 'serde_json="1"', 'serde={version="1",features=["derive"]}',
    'futures-util="0.3"', 'reqwest={version="0.12",default-features=false,features=["rustls-tls","stream","gzip","http2"]}'
)
$manifest | Set-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Encoding utf8
$env:YLMCL_SOURCE_HEAD = (git -C $tree rev-parse HEAD).Trim()
$env:YLMCL_PRODUCTION_INPUT = (git -C $tree log -1 --format=%H -- crates/).Trim()
$env:YLMCL_ORCH_HELPERS = Join-Path $tree 'crates/ylmcl-orchestrator/tests/install_orchestrator.rs'
$env:YLMCL_REVIEW_MODULES = Join-Path $source 'real-modules.rs'
$env:YLMCL_ADMISSION_SOURCE = Join-Path $tree 'crates/ylmcl-download/src/admission.rs'
$env:YLMCL_QUEUE_PROBE_SOURCE = Join-Path $PSScriptRoot 'cross-review-queue-probe.rs'
$env:CARGO_TARGET_DIR = $BuildTarget
Copy-Item -LiteralPath (Join-Path $tree 'Cargo.lock') -Destination (Join-Path $root 'Cargo.lock')
# Adapt the standalone package graph while retaining the owning tree's resolutions.
$hostTriple = ((rustc -vV | Select-String '^host: ').ToString() -replace '^host: ', '').Trim()
cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --format-version 1 --filter-platform $hostTriple --offline | Out-Null
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --release --manifest-path (Join-Path $root 'Cargo.toml') --locked --offline
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Copy-Item -LiteralPath (Join-Path $BuildTarget 'release/ylmcl-cross-review-validation.exe') -Destination (Join-Path $root 'audit.exe')
