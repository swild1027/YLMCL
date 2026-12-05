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
    Invoke-Control '下载游戏'
    Select-TestChoice 'Minecraft 版本' '搜索版本，如 1.21.1' '1.21.11'
    # Browsing a different highlight must not change the committed version.
    Select-TestChoice 'Minecraft 版本' '搜索版本，如 1.21.1' '1.21.1' -Escape
    Invoke-Control '仅创建实例';[void](Wait-Value {Record '1.21.11'} 'Escape kept 1.21.11')
    Select-TestChoice 'Minecraft 版本' '搜索版本，如 1.21.1' '1.21.1'
    Invoke-Control 'Fabric 加载器'
    Select-TestChoice 'Fabric 版本' '查找版本' '0.16.14'
    Invoke-Control '仅创建实例'
    $r=Wait-Value {Record '1.21.1'} 'exact game version in actual instance model'
    if(!($r.components|Where-Object {$_.id -eq 'fabric' -and $_.version -eq '0.16.14'})){throw 'Selected loader did not reach the instance model'}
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
    Write-Output "Verified anchored exact version, Escape, focus return and backend loader selection (live install: $Install): $dir"
}finally{Close-Pilot}
