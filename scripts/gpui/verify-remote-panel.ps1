
# Exercise the native window with the loopback fixture only. No real credentials or servers.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$SuiteZip,
    [Parameter(Mandatory)][string]$Scratch,[Parameter(Mandatory)][string]$Base
)
$ErrorActionPreference='Stop'
$key=$env:YLMCL_PANEL_FIXTURE_KEY
$env:YLMCL_PANEL_FIXTURE_KEY=$null
if($env:YLMCL_PANEL_CAPTURE_SCRIPT){. $env:YLMCL_PANEL_CAPTURE_SCRIPT}
if($Base -notmatch '^http://127\.0\.0\.1:[0-9]+/desk$' -or $key -notmatch '^[a-f0-9-]{36}$'){throw 'Run via the private loopback fixture runner.'}
. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('panel-'+[guid]::NewGuid().ToString('N').Substring(0,8)))).FullName
$data=Join-Path $dir 'data'
function Enter-Endpoint {
    $field=(Find-TestElement '面板地址' ([Windows.Automation.ControlType]::Edit) -Enabled)
    $pattern=$field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $pattern.SetValue($Base)
    [void](Wait-Value { $pattern.Current.Value -ceq $Base } 'fixture address entered')
}
function Enter-Key([string]$Label='面板 API 密钥') {
    $field=Find-TestElement $Label ([Windows.Automation.ControlType]::Edit) -Enabled
    if(!$field.Current.IsPassword){throw 'Credential control is not a protected password field'}
    Focus-TestControl $Label
    [void](Wait-Value { $ui::FocusedElement.Current.Name -eq $Label } 'password field focused')
    Send-TestKeys $key
    Start-Sleep -Milliseconds 200
}
function Find-Name([string]$Name) {
    $ui::FromHandle($app.MainWindowHandle).FindFirst($scope,
        [Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name))
}
function See([string]$Name) {
    [void](Wait-Value {Find-Name $Name} $Name 23)
}
function Absent([string]$Name) {
    if(Find-Name $Name){throw "Unexpected control or value: $Name"}
}
$app=Start-Pilot @('--server-console')
$failure=$null
try{
    Choose-Path '载入服主套件' $SuiteZip
    Invoke-Control '连接远程面板'; Invoke-Control '按节点与实例 ID 连接'
    See '节点 ID（daemonId）'; Invoke-Control '改为选择实例'
    Enter-Endpoint; Enter-Key
    Invoke-Control '读取可管理实例'
    Select-TestChoice '绑定哪一台游戏服' '搜索实例' '北岸测试服' -SearchMode Hidden
    Invoke-Control '验证并接入'
    See '已停服'; Absent '启动这台游戏服'
    if(Get-Command Shot -ErrorAction SilentlyContinue){Shot $app (Join-Path $dir 'MCSManager 只读.png')}
    $envelope=Wait-Value {Get-ChildItem "$data/server-suite/data/panels" -File -Filter 'mcsm-*.panel' -ErrorAction SilentlyContinue|Select-Object -First 1} 'protected connection record'
    $raw=[Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($envelope.FullName))
    if($raw.Contains($key) -or $raw.Contains($Base)){throw 'Connection is not protected on disk'}
    Invoke-Control '运行输出'; See '复制当前输出'
    if(Get-Command Shot -ErrorAction SilentlyContinue){Shot $app (Join-Path $dir 'MCSManager 运行输出.png')}
    Invoke-Control '配置文件'; See '查看完整原文（可能含私密字段）'
    if(Get-Command Shot -ErrorAction SilentlyContinue){Shot $app (Join-Path $dir 'MCSManager 配置摘要.png')}
    Invoke-Control '查看完整原文（可能含私密字段）'; See '隐藏完整原文'
    Invoke-Control '隐藏完整原文'
    $export=(New-Item -ItemType Directory -Path (Join-Path $dir 'export')).FullName
    Choose-Path '另存文本到此电脑…' $export -Folder
    [void](Wait-Value {
        $path=Join-Path $export 'server.properties'
        if(Test-Path -LiteralPath $path){(Get-Content -Raw -LiteralPath $path).Contains('rcon.password=fixture-only')}
    } 'verified exported full configuration')
    Invoke-Control '运行概况'; Invoke-Control '管理这条面板连接'; Invoke-Control '更新密钥与操作权限'
    Enter-Key '新的面板 API 密钥'; Toggle-Control '允许启停这台实例'; Toggle-Control '允许在此实例创建面板备份或 ZIP 归档'
    Invoke-Control '验证并保存'; Invoke-Control '启动这台游戏服'; See '进程运行中'
    Invoke-Control '停止这台游戏服'; See '确认停止'; Start-Sleep -Milliseconds 250; Click-TestPointAt '取消'
    [void](Wait-Value {!(Find-Name '确认停止')} 'first confirmation dismissed')
    See '进程运行中'
    Invoke-Control '停止这台游戏服'; See '确认停止'; Start-Sleep -Milliseconds 250; Click-TestPointAt '确认停止'
    [void](Wait-Value {!(Find-Name '确认停止')} 'submitted confirmation dismissed')
    See '已停服'
    Invoke-Control '面板备份'; Toggle-Control 'world'; Invoke-Control '提交停服 ZIP 归档'
    [void](Wait-Value {
        Get-ChildItem "$data/server-suite/data/panels/requests" -File -Filter 'mcsm-*-backup-*.json' -ErrorAction SilentlyContinue |
            Where-Object { (Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json).result.name -like 'ylmcl-archive-*.zip' } |
            Select-Object -First 1
    } 'signed ZIP receipt')
    [void](Control '刷新清单')
    if(Get-Command Shot -ErrorAction SilentlyContinue){Shot $app (Join-Path $dir 'MCSManager 存档归档.png')}
    Invoke-Control '管理服务器'; Invoke-Control '连接远程面板'
    Select-TestChoice '游戏管理面板' '搜索' '翼龙 · Client API 1.x' -SearchMode Hidden
    Absent '按节点与实例 ID 连接'
    Enter-Endpoint;Enter-Key;Invoke-Control '读取可管理实例'
    Invoke-Control '读取下一页实例'
    Select-TestChoice '绑定哪一台游戏服' '搜索实例' '翼龙测试' -SearchMode Hidden
    Toggle-Control '允许启停这台实例';Toggle-Control '允许在此实例创建面板备份或 ZIP 归档'
    Invoke-Control '验证并接入';See '已停服'
    Invoke-Control '日志文件';Absent '复制当前输出';Invoke-Control '读取日志文件';See '复制当前输出'
    Invoke-Control '运行概况';Invoke-Control '启动这台游戏服';See '进程运行中'
    Absent '停止这台游戏服';Absent '重启这台游戏服'
    Invoke-Control '面板备份';Invoke-Control '创建面板备份'
    [void](Wait-Value {
        Get-ChildItem "$data/server-suite/data/panels/requests" -File -Filter 'ptero-*-backup-*.json' -ErrorAction SilentlyContinue |
            Where-Object { (Get-Content -LiteralPath $_.FullName -Raw | ConvertFrom-Json).result.id } | Select-Object -First 1
    } 'signed Pterodactyl creation receipt')
    [void](Wait-Value {
        $result=Find-Name '刷新清单'
        if($result -and $result.Current.IsEnabled){$true}
    } 'updated Pterodactyl list')
    if(Get-Command Shot -ErrorAction SilentlyContinue){Shot $app (Join-Path $dir '翼龙备份.png')}
    Invoke-Control '运行概况';Invoke-Control '管理这条面板连接';Invoke-Control '移除此连接'
    See '确认移除'; Start-Sleep -Milliseconds 250; Click-TestPointAt '确认移除'
    [void](Wait-Value { !(Get-ChildItem "$data/server-suite/data/panels" -File -Filter 'ptero-*.panel') } 'removed only the local Pterodactyl record')
    if(!(Test-Path -LiteralPath $envelope.FullName)){throw 'Removing Pterodactyl changed the MCSManager connection'}
    Write-Output "Native signed remote panel check passed: $dir"
}catch{
    $failure=$_
    Write-Output "Native remote failure evidence: $dir"
    Write-Output $_.ScriptStackTrace
    if(Get-Command Shot -ErrorAction SilentlyContinue){
        try { Shot $app (Join-Path $dir 'failure.png') } catch { Write-Warning "Capture also failed: $_" }
    }
    throw
}finally{
    try{Close-Pilot}catch{if(!$failure){throw};Write-Warning "Cleanup also failed: $_"}
}
