
# Real native window against a fresh signed suite. No EULA is accepted and no
# server is run. The historical receipt below is a local state fixture only.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$SuiteZip,
    [Parameter(Mandatory)][string]$Scratch,[scriptblock]$Capture,[switch]$OnlineCatalogs
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('intake-'+[guid]::NewGuid().ToString('N').Substring(0,8)))).FullName
$data=Join-Path $dir 'data'
$fleet=Join-Path $data 'server-suite/data/instances.json'
$positions=Join-Path $data 'native-desktop/operator-selection.json'
function Shot-State([string]$Name){if($Capture){& $Capture $app (Join-Path $dir ($Name+'.png'))}}
function Assert-Disabled([string]$Name){
    $el=Find-TestElement $Name ([Windows.Automation.ControlType]::Button)
    if($el.Current.IsEnabled){throw "Expected disabled action: $Name"}
}
function Register-Fixture([string]$Name){
    $root=(New-Item -ItemType Directory -Path (Join-Path $dir $Name)).FullName
    'level-name=岸边世界' | Set-Content -Encoding utf8NoBOM -LiteralPath (Join-Path $root 'server.properties')
    New-Item -Type Directory -Path (Join-Path $root '岸边世界') | Out-Null
    Invoke-Control '管理服务器'
    Invoke-Control '导入已有服务端'
    Choose-Path '浏览目录' $root -Folder
    [void](Control $root)
    Shot-State ("所选目录 "+$Name)
    Invoke-Control '识别目录'
    $before=if(Test-Path -LiteralPath $fleet){Get-Content -Raw -LiteralPath $fleet}else{''}
    $accept = '接入这个目录：'+$Name
    [void](Find-TestElement $accept ([Windows.Automation.ControlType]::Button) -Enabled)
    Shot-State ("已识别 "+$Name)
    if((Test-Path -LiteralPath $fleet) -and (Get-Content -Raw -LiteralPath $fleet) -ne $before){throw 'Inspect wrote a registration'}
    if($Name -eq '河岸实验服'){
        Shot-State '接入预览'
        Invoke-Control '导入已有服务端'
        if((Test-Path -LiteralPath $fleet) -and (Get-Content -Raw -LiteralPath $fleet) -ne $before){throw 'Dismissing preview wrote a registration'}
        Invoke-Control '导入已有服务端'
    }
    Click-TestElement (Find-TestElement $accept ([Windows.Automation.ControlType]::Button) -Enabled) $accept
    $entry=Wait-Value {
        if(Test-Path -LiteralPath $fleet){
            (Get-Content -Raw -LiteralPath $fleet|ConvertFrom-Json)|Where-Object {$_.name -eq $Name}
        }
    } "registered $Name"
    [void](Wait-Value {if(Test-Path -LiteralPath $positions){(Get-Content -Raw -LiteralPath $positions|ConvertFrom-Json) -eq $entry.id}} "selected $Name")
    return $entry
}
$app=Start-Pilot @('--server-console')
$failure=$null
try {
    Choose-Path '载入服主套件' $SuiteZip
    [void](Control '导入已有服务端')
    Shot-State '我的服务器'
    $alpha=Register-Fixture '河岸实验服'
    $beta=Register-Fixture '联机备机'
    Invoke-Control '管理服务器'
    Invoke-Control '管理 河岸实验服'
    [void](Wait-Value { (Get-Content -Raw -LiteralPath $positions|ConvertFrom-Json) -eq $alpha.id } 'returned to first server')
    Invoke-Control '管理服务器'
    Invoke-Control '查看建服任务'
    [void](Control '新建服务端')
    Shot-State '建服任务'
    # Exercise a persisted successful row referencing Beta. Reading it must not
    # change the current server; only its explicit management action may do so.
    $journal=(New-Item -ItemType Directory -Path (Join-Path $data 'server-suite/creation-tasks')).FullName
    $done=@{id='aa112233445566778899001122334455';attempt=1;started=1796556000;phase='publish';status='done';manager=$true;input=@{title='已登记历史回执（夹具）';kind='Vanilla';version='1.20.1'};result=@{id=$beta.id;name=$beta.name}}
    ConvertTo-Json -InputObject @($done) -Depth 8 -Compress | Set-Content -LiteralPath (Join-Path $journal 'tasks.json') -Encoding utf8NoBOM
    Invoke-Control '刷新'
    [void](Control '管理这台服务器')
    if((Get-Content -Raw -LiteralPath $positions|ConvertFrom-Json) -ne $alpha.id){throw 'Viewing the completed receipt changed server'}
    Shot-State '任务回执'
    Invoke-Control '管理这台服务器'
    [void](Wait-Value { (Get-Content -Raw -LiteralPath $positions|ConvertFrom-Json) -eq $beta.id } 'explicit management selected second server')
    Invoke-Control '管理服务器'
    Invoke-Control '新建服务端'
    [void](Control '社区整合包')
    if($OnlineCatalogs){
        Select-TestChoice '发行类型' '搜索' '快照 / 测试版' -SearchMode Hidden
        Select-TestChoice '发行类型' '搜索' '正式版' -SearchMode Hidden
        Select-TestChoice 'Minecraft 版本' '搜索 Minecraft 版本' '1.20.1' -SearchMode Shown
        Assert-Disabled '下载并创建'
        Shot-State '新建原版'
        Invoke-Control 'Paper'
        Select-TestChoice 'Minecraft 版本' '搜索 Minecraft 版本' '1.20.1' -SearchMode Shown
        Assert-Disabled '下载并创建'
        Shot-State '新建 Paper'
    }else{Invoke-Control 'Paper'}
    Invoke-Control '社区整合包'
    [void](Control '搜索')
    if($OnlineCatalogs){
        $query=(Find-TestElement '整合包名称' ([Windows.Automation.ControlType]::Edit)).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
        $query.SetValue('Better MC')
        [void](Wait-Value { $query.Current.Value -ceq 'Better MC' } 'entered community query')
        Select-TestChoice '来源' '搜索' 'Modrinth' -SearchMode Hidden
        Select-TestChoice '适配 Minecraft 版本' '搜索筛选版本' '1.20.1' -SearchMode Shown
        $project=Wait-Value {
            $ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)) |
                Where-Object { $_.Current.Name -like '选择版本：*Better MC*' -and $_.Current.IsEnabled } |
                Select-Object -First 1
        } 'real Modrinth project' 35
        $project.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        [void](Wait-Value {(Get-TestPickerValue 'Minecraft 版本') -eq '1.20.1' } 'exact version carried to releases')
        $file=Wait-Value {
            $ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)) |
                Where-Object { $_.Current.Name -like '选用此发行版：*' -and $_.Current.IsEnabled } |
                Select-Object -First 1
        } 'real Modrinth compatible file' 35
        $file.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
        Assert-Disabled '下载并创建'
        Shot-State '选定社区发行版'
        Invoke-Control '改选发行版'
        Invoke-Control '返回整合包目录'
        if((Get-TestPickerValue '适配 Minecraft 版本') -ne '1.20.1'){throw 'Returning lost version filter'}
        if($query.Current.Value -cne 'Better MC'){throw 'Returning lost search'}
    }
    Invoke-Control '返回我的服务器'
    [void](Control '导入已有服务端')
    if(@(Get-Content -Raw -LiteralPath $fleet|ConvertFrom-Json).Count -ne 2){throw 'The wizard changed server registrations without EULA or submission'}
    Write-Output "Verified signed inspect/confirm and registry, empty/history task and explicit selection, three creation modes (live catalogs: $OnlineCatalogs); no EULA accepted or server started: $dir"
}catch{
    $failure=$_
    try{Shot-State '故障现场'}catch{Write-Warning "Capture failed: $_"}
    throw $failure
}finally{
    try{Close-Pilot}catch{
        if(!$failure){throw}
        Write-Warning "Window cleanup also failed: $_"
    }
}
