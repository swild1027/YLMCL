# Explicit live-source smoke. --Install performs a real install into a fresh
# profile; no login, user instance, production suite or old browser data used.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Scratch,[switch]$Install,[int]$InstallTimeout=900)
$ErrorActionPreference='Stop';. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('catalog-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data
function Record([string]$Game) {
    Get-ChildItem "$data/instances" -Directory -Filter 'i-*' -ErrorAction SilentlyContinue|ForEach-Object{
        $file=Join-Path $_.FullName 'instance.json'
        if(Test-Path $file){$r=Get-Content -Raw -LiteralPath $file|ConvertFrom-Json;if($r.components|Where-Object {$_.id -eq 'game' -and $_.version -eq $Game}){$r}}
    }|Select-Object -First 1
}
$app=Start-Pilot
try{
    Invoke-Control '下载中心'
    function FindGame([string]$value){
        Focus-TestControl '搜索游戏版本'
        (Control '搜索游戏版本').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($value)
        [void](Wait-Value {if((Control '搜索游戏版本').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -eq $value){$true}} 'updated version query')
        Click-TestPointAt ("选择 Minecraft "+$value)
    }
    FindGame '1.21.11';Invoke-Control '仅创建实例';[void](Wait-Value {Record '1.21.11'} 'exact 1.21.11 in instance')
    Invoke-Control '返回游戏版本列表';if((Control '搜索游戏版本').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -ne '1.21.11'){throw 'Back lost version search'}
    FindGame '1.21.1';Click-TestPointAt 'Fabric Loader'
    # Use the actual source's first compatible release, not a pinned release
    # that may move down or disappear. Compare its exact identity on disk.
    $choice=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button))|Where-Object {$_.Current.Name -like 'Fabric Loader *' -and $_.Current.IsEnabled}|Select-Object -First 1} 'Fabric versions' 85
    $label=$choice.Current.Name;$release=$label.Substring('Fabric Loader '.Length)
    $choice.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
    Invoke-Control '仅创建实例'
    $r=Wait-Value {Record '1.21.1'} 'exact game version in actual instance model'
    if(!($r.components|Where-Object {$_.id -eq 'fabric' -and $_.version -eq $release})){throw 'Selected loader did not reach the instance model'}
    Invoke-Control '在首页查看实例';[void](Control '安装 / 校验实例')
    if($Install){
        Invoke-Control '安装 / 校验实例'
        [void](Control '返回任务列表')
        $fact=Wait-Value {
            Get-ChildItem "$data/acquisition/tasks" -File -Filter '*.json' -ErrorAction SilentlyContinue|ForEach-Object{
                $f=(Get-Content $_.FullName -Raw|ConvertFrom-Json).facts
                if($f.instance_id -eq $r.id){
                    if($f.state -in 'failed','cancelled','requires_resume'){throw "Install ended: $($f.state) $($f.error.message)"}
                    if($f.state -eq 'succeeded'){$f}
                }
            }|Select-Object -First 1
        } 'committed acquisition receipt' $InstallTimeout
        $installed=Record '1.21.1'
        if(!$installed.last_install.marker -or !(Test-Path -LiteralPath $installed.last_install.marker)){throw 'Missing version marker for committed task'}
        Close-Pilot;$app=Start-Pilot;Invoke-Control '下载任务';Invoke-Control ('查看任务：'+$fact.title)
        [void](Control '在首页查看实例')
    }
    Write-Output "Verified catalog search/return and exact selected game/loader written by the engine (live install: $Install): $dir"
}finally{Close-Pilot}
