param(
  [Parameter(Mandatory = $true)][string]$BuildTarget,
  [Parameter(Mandatory = $true)][string]$NewScratch
)
$ErrorActionPreference = 'Stop'
$resolvedBuild = (Resolve-Path -LiteralPath $BuildTarget).Path
$dependencies = Join-Path $resolvedBuild 'release/deps'
function Find-AuditLibrary([string]$Name) {
  $library = Get-ChildItem -LiteralPath $dependencies -Filter "lib$Name-*.rlib" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if (-not $library) { throw "Missing release dependency $Name; run the release orchestrator benchmark first." }
  return $library.FullName
}
$source = Join-Path $PSScriptRoot 'cache-read-audit.rs'
$executable = Join-Path $resolvedBuild 'cache-read-audit.exe'
$storageLibrary = Find-AuditLibrary 'ylmcl_storage'
$tokioLibrary = Find-AuditLibrary 'tokio'
$jsonLibrary = Find-AuditLibrary 'serde_json'
& rustc --edition=2021 -C opt-level=3 --crate-name cache_read_audit $source -L "dependency=$dependencies" --extern "ylmcl_storage=$storageLibrary" --extern "tokio=$tokioLibrary" --extern "serde_json=$jsonLibrary" -o $executable
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& $executable $NewScratch
exit $LASTEXITCODE
