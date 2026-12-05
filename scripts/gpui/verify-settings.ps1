# Operate normal routes in a fresh profile. Do not use a real CurseForge key.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Scratch,[scriptblock]$Capture)
$ErrorActionPreference='Stop';. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('settings-flow-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir 'data';$prefs=Join-Path $data 'native-desktop/workspace.json';$engine=Join-Path $data 'launcher.json'
function NamedEdit([string]$Name){
    Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.AndCondition]::new(
      [Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name),[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Edit)))} "edit: $Name"
}
function SetField([string]$Name,[string]$Value){(NamedEdit $Name).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($Value)}
function Choice([string]$Field,[string]$Label){
    Focus-TestControl $Field;Send-TestKeys '{ENTER}';[void](Control '搜索');Click-TestPointAt $Label
    [void](Wait-Value {if((Control $Field).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -eq $Label){$true}} "chosen $Field = $Label")
}
function Saved([string]$Path,[scriptblock]$Test){[void](Wait-Value {if((Test-Path -LiteralPath $Path) -and (& $Test (Get-Content -Raw -LiteralPath $Path|ConvertFrom-Json))){$true}} "persisted $Path")}
$app=Start-Pilot
try{
    Invoke-Control '启动器设置';Click-TestPointAt '浅色';Saved $prefs {param($s)$s.color -eq 'light'}
    Click-TestPointAt '樱花林';Saved $prefs {param($s)$s.biome -eq 'cherry'};if($Capture){& $Capture $app (Join-Path $dir 'appearance.png')}
    Invoke-Control '游戏默认值';Invoke-Control '游戏隔离';Choice '默认隔离策略' '隔离可加载模组的版本';Invoke-Control '保存默认策略';Saved $engine {param($s)$s.isolation_policy -eq 'mod_capable'}
    Invoke-Control '运行条件';Click-TestPointAt '游戏窗口';SetField '窗口标题' '林间生存 · QA';Invoke-Control '下载';Invoke-Control '游戏默认值'
    if((NamedEdit '窗口标题').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -ne '林间生存 · QA'){throw 'Tab change lost draft'}
    Invoke-Control '保存游戏默认值';if($Capture){& $Capture $app (Join-Path $dir 'save-game.png')};Saved $engine {param($s)$s.launch_defaults.window_title -eq '林间生存 · QA' -and $s.isolation_policy -eq 'mod_capable'}
    Invoke-Control '下载';Choice '版本列表来源' '镜像优先';Invoke-Control '保存下载偏好';Saved $engine {param($s)$s.settings.sources.version_list -eq 'mirror_first' -and $s.settings.sources.file_downloads -eq 'official_first' -and $s.launch_defaults.window_title -eq '林间生存 · QA'}
    Invoke-Control '社区与凭据';[void](Control 'CurseForge API Key');Invoke-Control '通知与维护';[void](Control '定位资料目录')
    Invoke-Control '服主控制台';[void](Control '客户端模式');if($Capture){& $Capture $app (Join-Path $dir 'operator-day.png')}
    Invoke-Control '客户端模式';[void](Control '定位资料目录');Invoke-Control '外观';[void](Control '樱花林')
}finally{Close-Pilot}
$app=Start-Pilot
try{
    Invoke-Control '启动器设置';$chosen=(Control '樱花林').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState
    if($chosen -ne [Windows.Automation.ToggleState]::On){throw 'Reopened profile lost selected palette'}
    Write-Output "Passed: player biome/window mode, restart, both workspaces, scoped save, preserved draft and independent download sources ($dir)"
}finally{Close-Pilot}
