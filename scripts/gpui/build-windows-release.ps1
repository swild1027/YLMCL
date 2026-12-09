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

& cargo +1.100.0 build --locked --release --target-dir $Target --manifest-path $desktop --bin ylmcl-gpui
if ($LASTEXITCODE -ne 0) { throw 'Launcher build failed.' }
& cargo +1.100.0 build --locked --release --target-dir $Target --manifest-path $workspace -p ylmcl-session --bin ylmcl-session-supervisor
if ($LASTEXITCODE -ne 0) { throw 'Session supervisor build failed.' }
foreach ($name in 'ylmcl-gpui.exe', 'ylmcl-session-supervisor.exe') {
    Copy-Item -LiteralPath (Join-Path $Target ('release/' + $name)) -Destination $Artifact
}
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
