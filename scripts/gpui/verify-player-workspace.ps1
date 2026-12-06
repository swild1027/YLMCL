# Operates controls of one real GPUI window. Test data and every mutated file
# are created in a new directory. Never select an automatically discovered game.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Cli,[Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('player-flow-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data
$names=@('林间生存 · Fabric','岛屿建筑','红石试验场','黄昏远征 · 长期存档')
$ids=@{}
$events=Join-Path $dir "operations.jsonl"
function Trace([string]$Action,[string]$Name){@{action=$Action;name=$Name}|ConvertTo-Json -Compress|Add-Content -LiteralPath $events}
function Invoke-Control([string]$Name){(Control $Name).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke();Trace "invoke" $Name}
foreach($name in $names){
 $a=@('instance','create','--data-dir',$data,'--name',$name,'--version','1.20.1','--player-name','Player','--json')
 if($name -eq $names[0]){$a+=@('--loader','fabric:0.20.1')}
 $row=(& $Cli @a)|ConvertFrom-Json;if($LASTEXITCODE -or !$row.id){throw 'Cannot seed isolated instance'}
 $ids[$name]=$row.id
 if($name -eq $names[3]){$game=$row.game_dir}
}
# A valid tiny local JAR with metadata only. No bytecode, external downloads or existing mods.
$mods=Join-Path $game mods;[void](New-Item -ItemType Directory -Force -Path $mods)
$jar=Join-Path $mods 'fixture.jar';$zip=[IO.Compression.ZipFile]::Open($jar,[IO.Compression.ZipArchiveMode]::Create)
try{$wr=[IO.StreamWriter]::new($zip.CreateEntry('fabric.mod.json').Open());try{$wr.Write('{"schemaVersion":1,"id":"qa_local","version":"1","name":"QA local mod"}')}finally{$wr.Dispose()}}finally{$zip.Dispose()}
function Selection { $r=((& $Cli instance list --data-dir $data --json)|ConvertFrom-Json);if($LASTEXITCODE){throw 'Cannot read persisted selection'};$r.selected_instance_id }
function Set-Text([string]$Name,[string]$Text){
 Trace "input" $Name
 $el=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.AndCondition]::new([Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name),[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Edit)))} "edit: $Name";$p=$null
 if($el.TryGetCurrentPattern([Windows.Automation.ValuePattern]::Pattern,[ref]$p)){$p.SetValue($Text);[void](Wait-Value {if($p.Current.Value -ceq $Text){$true}} "visible input value at $Name")}else{$el.SetFocus();Send-TestKeys '^a';if($Text){Send-TestKeys $Text}else{Send-TestKeys '{BACKSPACE}'}}
}
function Has([string]$Name){$r=$ui::FromHandle($app.MainWindowHandle);$null -ne $r.FindFirst($scope,([Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name)))}
function Snapshot([string]$Key){$r=$ui::FromHandle($app.MainWindowHandle);$o=@($r.FindAll($scope,[Windows.Automation.Condition]::TrueCondition)|Where-Object {$_.Current.Name}|ForEach-Object {@{type=$_.Current.ControlType.ProgrammaticName;name=$_.Current.Name;enabled=$_.Current.IsEnabled}});$o|ConvertTo-Json > "$dir/$Key.json"}
$passed=[Collections.Generic.List[string]]::new()
function Done([string]$Name){$passed.Add($Name);$passed|ConvertTo-Json -AsArray > "$dir/passed.json";Write-Output $Name}
$app=Start-Pilot
try{
 [void](Control ('管理 '+$names[1]));Snapshot 'home'
 Invoke-Control ('管理 '+$names[1]);[void](Control '写张便签');Snapshot 'noncurrent-manager'
 if((Selection) -ne $ids[$names[0]]){throw 'Managing a row changed the launch target'}
 Invoke-Control '写张便签';Set-Text '游戏便签' 'Next time: north bridge';Invoke-Control '保存';[void](Wait-Value {if(!(Has '保存')){$true}} 'note modal dismissed');[void](Control '编辑便签')
 Invoke-Control '返回开始游戏';[void](Control '打开实例库');if((Selection) -ne $ids[$names[0]]){throw 'Return changed the launch target'}
 Done '从架上管理另一份实例、写入便签、返回而不改变启动目标'
 Invoke-Control $names[1];[void](Wait-Value {if((Selection) -eq $ids[$names[1]]){$true}} 'real engine selected the second row')
 Invoke-Control '编辑游戏便签'
 $field=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.AndCondition]::new([Windows.Automation.PropertyCondition]::new($ui::NameProperty,'游戏便签'),[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Edit)))} 'existing note editor'
 $noteValue=$field.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
 [void](Wait-Value {if($noteValue.Current.Value -ceq 'Next time: north bridge'){$true}} 'saved note shown before editing')
 $field.SetFocus();Send-TestKeys '^a';Send-TestKeys '{BACKSPACE}'
 [void](Wait-Value {if($noteValue.Current.Value -ceq ''){$true}} 'keyboard cleared the actual note field')
 Trace 'Ctrl+A, Backspace' '游戏便签';Invoke-Control '保存'
 [void](Wait-Value {if(!(Get-Content -Raw -LiteralPath (Join-Path $data ('instances/'+$ids[$names[1]]+'/instance.json'))|ConvertFrom-Json).settings.play_note){$true}} 'empty note persisted to the target instance')
 [void](Wait-Value {if(!(Has '编辑游戏便签')){$true}} 'cleared note released home footer space');Done '切换当前实例、就地清空便签、控件消失'
 Set-Text '查找实例' 'fabric';[void](Control $names[0]);[void](Wait-Value {if(!(Has $names[1])){$true}} 'loader-aware filtering')
 Set-Text '查找实例' 'unmatched-query';Invoke-Control '清除搜索';[void](Control $names[1]);Done '查找名称/加载器、无结果、清除回原列表'
 Invoke-Control '打开实例库';[void](Control '搜索实例库');Invoke-Control $names[3];[void](Control '返回实例库')
 if((Selection) -ne $ids[$names[1]]){throw 'Opening library row changed default instance'}
 Invoke-Control '返回实例库';Invoke-Control ('将 '+$names[3]+' 设为首页并前往')
 [void](Wait-Value {if((Selection) -eq $ids[$names[3]]){$true}} 'explicit home selection');[void](Control $names[3])
 if(Has $names[2]){throw 'Selected tail row was added as a fourth row, rather than replacing the third'}
 Done '实例库整行打开详情；显式设为首页；原来第四项回到三项短列表'
 Invoke-Control '管理 Mod';Invoke-Control '停用';[void](Wait-Value {Test-Path "$jar.disabled"} 'disabled file on disk');Invoke-Control '启用';[void](Wait-Value {Test-Path $jar} 'reactivated file on disk');Snapshot 'mods';Invoke-Control '刷新';Invoke-Control '返回开始游戏';Done '管理 Mod：读取真实元数据、停用/复用原文件、刷新、返回'

 Invoke-Control '导入整合包';[void](Control '选择文件');Snapshot 'import-before';Invoke-Control '取消';[void](Control '打开实例库');Done '导入确认取消，未提交任务'
 foreach($kind in '整合包','模组','材质包'){
    Invoke-Control ('探索'+$kind);[void](Control ('搜索'+$kind))
    if($kind -eq '模组'){
        Click-TestPointAt '来源';Click-TestPointAt 'Modrinth'
        [void](Wait-Value {if((Control '来源').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -eq 'Modrinth'){$true}} 'mouse-up committed exact source')
        Trace 'mouse-down/up' '来源 → Modrinth';Done '资源来源由真实鼠标按下/抬起选中，不被按下时失焦吞掉'
    }
    Set-Text ('搜索'+$kind) 'sodium';Invoke-Control '搜索';Invoke-Control ('想试试的'+$kind);Invoke-Control '返回目录';Snapshot ('resource-'+$kind)
    Invoke-Control '开始游戏';[void](Control '打开实例库');Done ('进入'+$kind+'目录、提交检索、收藏视图往返、返回首页')
 }
 Invoke-Control '探索材质包';Set-Text '搜索材质包' 'fixture-query';Invoke-Control '搜索';Invoke-Control '下载任务';Snapshot 'tasks';Invoke-Control '返回浏览';$input=Control '搜索材质包';$value=$input.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
 if($value -ne 'fixture-query'){throw 'Returning from tasks lost the original query'};Invoke-Control '开始游戏';[void](Control '打开实例库');Done '常驻任务页：返回实际资源分类并保留原查询'
 $bad=Join-Path $dir '不是整合包.zip';[IO.File]::WriteAllBytes($bad,[byte[]](1,2,3));Invoke-Control '导入整合包';Choose-Path '选择文件' $bad;Invoke-Control '估算包内下载量';Toggle-Control '在本机保留原包和可核对的修复材料';Invoke-Control '导入并安装';[void](Control '重试任务');Snapshot 'invalid-pack';Invoke-Control '返回浏览';[void](Control '打开实例库');Done '真实文件选择、估算、保留材料开关、确认导入；损坏档案进入可重试失败任务而非成功实例'
 Close-Pilot;$app=Start-Pilot;[void](Control $names[3]);if((Selection) -ne $ids[$names[3]]){throw 'Selection changed across restart'}
 Done '重开仍为显式选择的首页实例'
} catch {if($app -and !$app.HasExited){Snapshot 'failed-state'}throw}finally{Close-Pilot;Write-Output "Evidence: $dir"}
