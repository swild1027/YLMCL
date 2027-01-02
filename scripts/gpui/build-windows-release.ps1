param([Parameter(Mandatory)][string]$Output, [switch]$Preview)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
if (Test-Path -LiteralPath $Output) { throw 'Choose a new output directory.' }
$Artifact = (New-Item -ItemType Directory -Path $Output).FullName
$Target = if ($env:CARGO_TARGET_DIR) {
    [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, (Get-Location).Path)
} else {
    Join-Path $Root 'target/gpui-windows-release'
}
$desktop = Join-Path $Root 'desktop-gpui/Cargo.toml'
$workspace = Join-Path $Root 'Cargo.toml'

& cargo +1.100.0 build --locked --release --target-dir $Target --manifest-path $workspace -p ylmcl-session --bin ylmcl-session-supervisor
if ($LASTEXITCODE -ne 0) { throw 'Session supervisor build failed.' }
$supervisor = Join-Path $Target 'release/ylmcl-session-supervisor.exe'
$prior = @($env:YLMCL_EMBED_SUPERVISOR, $env:YLMCL_BETA_SUPERVISOR_PATH, $env:YLMCL_BETA_SUPERVISOR_SHA256)
try {
    if (!$Preview) {
        $env:YLMCL_EMBED_SUPERVISOR = '1'
        $env:YLMCL_BETA_SUPERVISOR_PATH = $supervisor
        $env:YLMCL_BETA_SUPERVISOR_SHA256 = (Get-FileHash -LiteralPath $supervisor -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    & cargo +1.100.0 build --locked --release --target-dir $Target --manifest-path $desktop --bin ylmcl-gpui
    if ($LASTEXITCODE -ne 0) { throw 'Launcher build failed.' }
} finally {
    $env:YLMCL_EMBED_SUPERVISOR, $env:YLMCL_BETA_SUPERVISOR_PATH, $env:YLMCL_BETA_SUPERVISOR_SHA256 = $prior
}
$launcher = Join-Path $Target 'release/ylmcl-gpui.exe'
if (!$Preview) {
    # Keep the legacy update pair in the build directory, never in the player archive.
    $python = $env:YLMCL_FIXTURE_PYTHON ?? 'python'
    & $python -I (Join-Path $Root 'scripts/release/player_zip.py') $launcher $supervisor (Join-Path $Artifact 'YLMCL.zip')
    if ($LASTEXITCODE -ne 0) { throw 'Player package failed.' }
    Get-FileHash -LiteralPath (Join-Path $Artifact 'YLMCL.zip') -Algorithm SHA256
    return
}
Copy-Item -LiteralPath $launcher, $supervisor -Destination $Artifact
if ($Preview) {
    Set-Content -LiteralPath (Join-Path $Artifact 'ylmcl-preview-profile.txt') -Value 'YLMCL_PREVIEW_PROFILE_V1' -Encoding ascii -NoNewline
    @'
请先把压缩包完整解压到可写的文件夹，再双击 ylmcl-gpui.exe。

这是隔离试用包。双击时使用同目录下的 preview-data，不会自动发现现有游戏资料。
首次启动显示空的实例列表是正常的。不要把候选包解压覆盖正式版。

请把 ylmcl-gpui.exe、ylmcl-session-supervisor.exe 和
ylmcl-preview-profile.txt 留在同一个目录。
'@ | Set-Content -LiteralPath (Join-Path $Artifact '使用说明.txt') -Encoding utf8BOM
}
Get-ChildItem -LiteralPath $Artifact -Filter '*.exe' | Get-FileHash -Algorithm SHA256
