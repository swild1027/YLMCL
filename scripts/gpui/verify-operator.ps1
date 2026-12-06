# Signed, local-only integration test. Never accepts an EULA or launches any
# server from an existing registry. All worlds and registrations are new copies.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$SuiteZip,
    [Parameter(Mandatory)][string]$ServerJar,[Parameter(Mandatory)][string]$ExistingEula,
    [Parameter(Mandatory)][string]$Java,[Parameter(Mandatory)][string]$Scratch
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
if(!(Select-String -LiteralPath $ExistingEula -Pattern '^\s*eula\s*=\s*true\s*$' -Quiet)){throw 'Provide an existing accepted QA EULA; the test does not grant acceptance.'}
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('operator-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data
foreach($lane in 'Alpha','Beta'){
    $root=(New-Item -Type Directory -Path "$dir/$lane/测试服" -Force).FullName
    $socket=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0);$socket.Start();$port=$socket.LocalEndpoint.Port;$socket.Stop()
    "server-ip=127.0.0.1
server-port=$port
level-name=qa-world
view-distance=3
simulation-distance=3
max-players=1
enable-rcon=false
enable-query=false"|Set-Content "$root/server.properties" -Encoding ascii
    if($lane -eq 'Alpha'){Copy-Item -LiteralPath $ServerJar -Destination "$root/server.jar";Copy-Item -LiteralPath $ExistingEula -Destination "$root/eula.txt"}
}
$app=Start-Pilot @('--server-console')
try{
    Choose-Path '载入服主套件' $SuiteZip
    Register-TestServer "$dir/Alpha/测试服"
    [void](Wait-Value {if(Test-Path "$data/server-suite/data/instances.json"){$true}} 'first registration')
    Invoke-Control '配置与扩展';Invoke-Control '启动参数'
    Choose-Path '选择 Java 可执行文件' $Java
    $alpha=(Get-Content "$data/server-suite/data/instances.json" -Raw|ConvertFrom-Json)[0].id
    [void](Wait-Value {if(Test-Path "$data/server-suite/data/servers/$alpha/preferences.json"){
        if((Get-Content "$data/server-suite/data/servers/$alpha/preferences.json" -Raw|ConvertFrom-Json).java){$true}
    }} 'saved Java preference')
    Select-TestChoice '开服程序' '搜索' 'server.jar' -SearchMode Hidden
    Register-TestServer "$dir/Beta/测试服"
    [void](Control '选择开服程序')
    Select-TestChoice '当前服务器' '查找服务器' '测试服 · Alpha' -SearchMode Hidden
    [void](Control '启动服务器')
    Select-TestChoice '当前服务器' '查找服务器' '测试服 · Beta' -SearchMode Hidden -Escape
    Invoke-Control '启动服务器';$started=$true
    [void](Wait-Value {if(Test-Path "$dir/Alpha/测试服/logs/latest.log"){Select-String -LiteralPath "$dir/Alpha/测试服/logs/latest.log" -SimpleMatch 'Done (' -Quiet}} 'real server ready' 90)
    Select-TestChoice '当前服务器' '查找服务器' '测试服 · Beta' -SearchMode Hidden;[void](Control '选择开服程序')
    Invoke-Control '终端'
    $send=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,([Windows.Automation.PropertyCondition]::new($ui::NameProperty,'发送指令')))} 'selected terminal rendered'
    if(!$send -or $send.Current.IsEnabled){throw 'Command must be disabled for selected stopped Beta'}
    if(Test-Path "$dir/Beta/测试服/qa-world"){throw 'Unexpected world in Beta'}
    Select-TestChoice '当前服务器' '查找服务器' '测试服 · Alpha' -SearchMode Hidden
    Invoke-Control '终端';Focus-TestControl '输入服务器指令，例如 list';Send-TestKeys 'list{ENTER}'
    [void](Wait-Value {Select-String -LiteralPath "$dir/Alpha/测试服/logs/latest.log" -SimpleMatch 'players online:' -Quiet} 'server command response')
    # A line that arrives while a non-console pane is open must still be read
    # from the signed log cursor when returning. The temporary server is the
    # only recipient of this command.
    $command=(Find-TestElement '输入服务器指令，例如 list' ([Windows.Automation.ControlType]::Edit) -Enabled).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
    [void](Wait-Value { $command.Current.Value -eq '' } 'previous command finished')
    $command.SetValue('say observation-split-qa')
    [void](Wait-Value { $command.Current.Value -eq 'say observation-split-qa' } 'test command entered')
    Invoke-Control '发送指令'
    Invoke-Control '配置与扩展';[void](Control '配置文件')
    [void](Wait-Value { Select-String -LiteralPath "$dir/Alpha/测试服/logs/latest.log" -SimpleMatch 'observation-split-qa' -Quiet } 'message during non-console pane')
    Start-Sleep -Milliseconds 1250
    Invoke-Control '运行';Invoke-Control '终端'
    $filter=Find-TestElement '筛选日志内容' ([Windows.Automation.ControlType]::Edit) -Enabled;$filter.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('observation-split-qa')
    [void](Wait-Value {
        $ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)) |
            Where-Object { $_.Current.Name -like '*observation-split-qa*' } | Select-Object -First 1
    } 'console caught up with the inactive pane')
    Write-Output "Verified the console caught up after returning from configuration: $dir"
    Invoke-Control '客户端模式';Invoke-Control '服主端模式';Invoke-Control '运行概况';Invoke-Control '保存并停服'
    [void](Wait-Value {Select-String -LiteralPath "$dir/Alpha/测试服/logs/latest.log" -SimpleMatch 'Saving worlds' -Quiet} 'manager saved world')
    [void](Control '启动服务器');$started=$false
    Invoke-Control '工作台设置';Toggle-Control '世界'
    [void](Wait-Value {if(!(Get-Content "$data/server-suite/data/servers/$alpha/preferences.json" -Raw|ConvertFrom-Json).showWorlds){$true}} 'overview preference saved')
    Invoke-Control '维护与交班';Focus-TestControl '接下来要做什么';Send-TestKeys 'qa handover';Invoke-Control '留下待办'
    $todo=Wait-Value {Get-ChildItem "$data/server-suite/data/servers/$alpha/todos" -File -Filter '*.json' -ErrorAction SilentlyContinue|Select-Object -First 1} 'handover created'
    Invoke-Control '记录处理结果';Focus-TestControl '实际处理结果';Send-TestKeys 'verified';Invoke-Control '完成待办'
    [void](Wait-Value {if((Get-Content $todo.FullName -Raw|ConvertFrom-Json).result -eq 'verified'){$true}} 'handover revision saved')
    [void](Wait-Value {if((Get-Content "$data/native-desktop/operator-selection.json" -Raw|ConvertFrom-Json) -eq $alpha){$true}} 'server selection persisted')
    Close-Pilot;$app=Start-Pilot @('--server-console')
    [void](Control '启动服务器')
    Write-Output "Verified signed installation, two same-name registrations, scoped start/command/save-stop, revision-bound handoff, preferences and restart: $dir"
}finally{
    # A failed UI assertion must not strand the isolated server. Re-select
    # only the unique Alpha registration in this test's private registry.
    if($started -and !$app.HasExited){
        try{
            if(!$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ui::NameProperty,'当前服务器'))){Invoke-Control '服主端模式'}
            if((Get-TestPickerValue '当前服务器') -ne '测试服 · Alpha'){
                Select-TestChoice '当前服务器' '查找服务器' '测试服 · Alpha' -SearchMode Hidden
            }
            Invoke-Control '运行';Invoke-Control '保存并停服';[void](Control '启动服务器')
        }
        catch{Write-Warning "Could not confirm normal stop of the isolated QA server at $dir : $_"}
    }
    Close-Pilot
}
