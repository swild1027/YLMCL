
# Signed native resource catalog, with a disposable non-runnable Fabric fixture.
# The script never launches a JVM or applies a maintenance plan.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$SuiteZip,
    [Parameter(Mandatory)][string]$Scratch,[scriptblock]$Capture,[switch]$LiveFile
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('operator-catalog-'+[guid]::NewGuid().ToString('N').Substring(0,8)))).FullName
$data=Join-Path $dir 'data'
$server=(New-Item -ItemType Directory -Path (Join-Path $dir '青石实验服')).FullName
$jar=[IO.Compression.ZipFile]::Open((Join-Path $server 'server.jar'),[IO.Compression.ZipArchiveMode]::Create)
try{
    $evidence=@{
        'META-INF/MANIFEST.MF'=@('Manifest-Version: 1.0','Main-Class: net.fabricmc.installer.ServerLauncher','') -join [char]10
        'install.properties'=@('game-version=1.20.1','fabric-loader-version=0.16.0','') -join [char]10
    }
    foreach($entry in $evidence.GetEnumerator()){
        $writer=[IO.StreamWriter]::new($jar.CreateEntry($entry.Key).Open())
        try{$writer.Write($entry.Value)}finally{$writer.Dispose()}
    }
}finally{$jar.Dispose()}
function Shot-State([string]$Name){if($Capture){& $Capture $app (Join-Path $dir ($Name+'.png'))}}
function Put-Text([string]$Label,[string]$Value){
    $field=(Find-TestElement $Label ([Windows.Automation.ControlType]::Edit) -Enabled).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    $field.SetValue($Value)
    [void](Wait-Value { $field.Current.Value -ceq $Value } "entered $Label")
}
function Find-Action([string]$Regex){
    Wait-Value{
        $ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)) |
            Where-Object { $_.Current.Name -match $Regex -and $_.Current.IsEnabled -and !$_.Current.IsOffscreen } | Select-Object -First 1
    } "action: $Regex" 35
}
function Click-Action([string]$Regex){(Find-Action $Regex).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()}
$app=Start-Pilot @('--server-console')
$failure=$null
try{
    Choose-Path '载入服主套件' $SuiteZip
    Invoke-Control '下载中心'
    Invoke-Control '已下载'
    [void](Find-TestElement '刷新' ([Windows.Automation.ControlType]::Button) -Enabled)
    Shot-State '空下载库'
    Invoke-Control '建服任务'
    [void](Control '新建服务端')
    Invoke-Control '资源下载'
    Invoke-Control '发现资源'
    Invoke-Control '数据包'
    [void](Find-TestElement 'Minecraft 版本筛选' ([Windows.Automation.ControlType]::ComboBox) -Enabled)
    Shot-State '数据包仅下载'
    Register-TestServer $server
    [void](Find-TestElement '配置与扩展' ([Windows.Automation.ControlType]::Button) -Enabled)
    Invoke-Control '下载中心'
    [void](Wait-Value {(Get-TestPickerValue '加载器') -eq 'Fabric' } 'default server loader' 30)
    [void](Wait-Value {(Get-TestPickerValue 'Minecraft 版本筛选') -eq '1.20.1' } 'default server game version' 30)
    Select-TestChoice '资源来源' '搜索' 'Modrinth' -SearchMode Hidden
    Put-Text '搜索服主资源' 'FerriteCore'
    Invoke-Control '搜索'
    Click-Action '^查看项目：.*(FerriteCore|铁氧体磁芯)'
    [void](Wait-Value {(Get-TestPickerValue '发行文件的游戏版本') -eq '1.20.1'} 'exact version present on files')
    [void](Find-Action '^只下载：')
    Shot-State '适配发行版'
    if($LiveFile){
        Click-Action '^下载并准备安装：'
        $library="$data/server-suite/downloads"
        $receipt=Wait-Value {
            Get-ChildItem $library -Recurse -File -Filter receipt.json -ErrorAction SilentlyContinue|Select-Object -First 1
        } 'verified catalog receipt' 90
        $item=Get-Content -LiteralPath $receipt.FullName -Raw|ConvertFrom-Json
        $file=Join-Path $receipt.DirectoryName $item.choice.file_name
        if((Get-FileHash -LiteralPath $file -Algorithm SHA1).Hash -ine $item.choice.sha1){throw 'Catalog file does not match the receipt'}
        $id=(Get-Content "$data/server-suite/data/instances.json" -Raw|ConvertFrom-Json)[0].id
        $pending = "$data/server-suite/data/servers/$id/maintenance/pending.json"
        $planned=Wait-Value {
            if(Test-Path -LiteralPath $pending) {
                (Get-Content -Raw -LiteralPath $pending|ConvertFrom-Json).changes |
                    Where-Object {$_.kind -eq 'modInstall' -and $_.choice.file_id -eq $item.choice.file_id -and $_.choice.sha1 -eq $item.choice.sha1} |
                    Select-Object -First 1
            }
        } 'same verified artifact in the server plan' 30
        $planHash = (Get-FileHash -LiteralPath $pending).Hash
        if($planned.sha256 -notmatch '^[a-f0-9]{64}$'){throw 'Invalid maintenance artifact hash'}
        $draft = Join-Path (Split-Path -Parent $pending) $planned.sha256
        if((Get-FileHash -LiteralPath $draft -Algorithm SHA256).Hash -ine $planned.sha256){throw 'Staged copy differs from verified artifact'}
        if(Test-Path -LiteralPath (Join-Path $server "mods/$($item.choice.file_name)")){throw 'Preparing an extension installed it directly'}
        Invoke-Control '已下载'
        [void](Find-TestElement '查看或撤回计划' ([Windows.Automation.ControlType]::Button) -Enabled)
        Shot-State '本机收据与待执行计划'
        Invoke-Control '移除下载';Invoke-Control '保留文件'
        if(!(Test-Path -LiteralPath $file)){throw 'Cancelled removal deleted the file'}
        Invoke-Control '移除下载';Invoke-Control '确认移除下载'
        [void](Wait-Value {!(Test-Path -LiteralPath $file)} 'explicitly removed local copy')
        if((Get-FileHash -LiteralPath $pending).Hash -ne $planHash -or
            (Get-FileHash -LiteralPath $draft -Algorithm SHA256).Hash -ine $planned.sha256){
            throw 'Removing the download changed the separately staged plan or file'
        }
        Invoke-Control '配置与扩展';Invoke-Control '待执行改动'
        [void](Control '待执行改动')
    }else{
        Invoke-Control '返回资源列表'
        if((Get-TestPickerValue 'Minecraft 版本筛选') -ne '1.20.1'){throw 'Returning lost Minecraft context'}
    }
    Write-Output "Verified native resource/download modes, loader/version context, compatible file and scoped save/stage/remove (live file: $LiveFile): $dir"
}catch{
    $failure=$_
    try{Shot-State '故障现场'}catch{Write-Warning "Capture failed: $_"}
    throw $failure
}finally{
    try{Close-Pilot}catch{if(!$failure){throw};Write-Warning "Window cleanup also failed: $_"}
}
