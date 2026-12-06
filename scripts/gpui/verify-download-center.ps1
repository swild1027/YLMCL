# Actual GPUI window, real catalog sources; create a separate profile on every run.
# Only the optional live-file step writes community bytes, to the two-world QA fixture.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Cli,[Parameter(Mandatory)][string]$Scratch,[scriptblock]$Capture,[switch]$LiveFile,[switch]$PickerBoundary)
$ErrorActionPreference='Stop';. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -Type Directory -Path (Join-Path $Scratch ('dc-flow-'+[guid]::NewGuid().ToString('N')))).FullName;$data=Join-Path $dir data
$seed=(& $Cli instance create --data-dir $data --name '下载中心测试实例' --version 1.21.1 --json)|ConvertFrom-Json
if(!$seed.id -or ![IO.Path]::GetFullPath($seed.game_dir).StartsWith(([IO.Path]::GetFullPath($data)+[IO.Path]::DirectorySeparatorChar),[StringComparison]::OrdinalIgnoreCase)){throw 'Fixture root is not in newly created profile'}
# Minimal registered-game marker and jar, not a playable installation. No JVM launched.
$versions=(New-Item -ItemType Directory -Force -Path (Join-Path $seed.game_dir 'versions/1.21.1')).FullName
'{"id":"1.21.1","type":"release"}'|Set-Content "$versions/1.21.1.json";[IO.Compression.ZipFile]::Open("$versions/1.21.1.jar",[IO.Compression.ZipArchiveMode]::Create).Dispose()
foreach($world in '霜林甲','霜林乙'){[void](New-Item -Type Directory -Path "$($seed.game_dir)/saves/$world" -Force);[IO.File]::WriteAllBytes("$($seed.game_dir)/saves/$world/level.dat",[byte[]](1,2,3))}
function Action([string]$Name){$c=Control $Name;$pat=$null;if($c.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern,[ref]$pat)){$pat.Invoke()}elseif($c.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern,[ref]$pat)){$pat.Toggle()}else{Click-TestPointAt $Name};if($Name -in "返回目录","取消","创建实例","确认安装","关闭"){Start-Sleep -Milliseconds 230}}
function Entry([string]$prefix){Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button))|Where-Object {$_.Current.IsEnabled -and ([string]$_.Current.Name).StartsWith($prefix)}|Select-Object -First 1} "visible action beginning $prefix" 50}
function SetField([string]$Name,[string]$Value){$el=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.AndCondition]::new([Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name),[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Edit)))} "field $Name";$p=$el.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern);$p.SetValue($Value)}
function ShotState([string]$Name){if($Capture){& $Capture $app (Join-Path $dir ($Name+'.png'))}}
function Trace([string]$Step){$Step|Add-Content (Join-Path $dir 'steps.txt')}
$app=Start-Pilot
try{
 Action '下载中心';[void](Control '手动创建实例');[void](Control '正式版');ShotState '01-版本目录';Trace 'root'
 Click-TestPointAt '特殊版本';[void](Entry '选择 Minecraft 15w14a');Click-TestPointAt '特殊版本'
 SetField '搜索游戏版本' '1.20.1';Action '选择 Minecraft 1.20.1';Click-TestPointAt 'Fabric Loader';Click-TestPointAt '高级选项';[void](Control '安装器 Java 路径');ShotState '02-安装方案';Action '返回游戏版本列表'
 if((Control '搜索游戏版本').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -ne '1.20.1'){throw 'Lost search on returning'};Trace 'version drilldown and return'
 Action '手动创建实例';SetField '实例名称' '手动精确版本';SetField 'Minecraft 精确版本' '1.19.4';Action '运行身份与 Java';SetField '离线玩家名称' 'CedarDemo';Action '创建实例'
 [void](Wait-Value {$r=(& $Cli instance list --data-dir $data --json|ConvertFrom-Json);$r.instances|Where-Object {$_.name -eq '手动精确版本' -and $_.id -eq $r.selected_instance_id}} 'manual receipt and active instance')
 Action '管理 手动精确版本';Action 'Mod 管理';Action '查找适配 Mod'
 if((Get-TestPickerValue '筛选 Minecraft 版本') -ne '1.19.4'){throw 'Mod entry did not carry the originating instance version'}
 Action '后退';[void](Control '查找适配 Mod')
 Action '下载中心';[void](Control '搜索游戏版本');Trace 'manual persisted and scoped Mod discovery'

 foreach($category in '模组','整合包','光影包','材质包','数据包'){
    Click-TestPointAt $category;Action ('想试试的'+$category);Action '返回目录'
    if($category -eq '整合包'){Action '导入本地整合包';[void](Control '选择文件');Send-TestKeys '{ESC}';Start-Sleep -Milliseconds 230}else{Action '已安装资源';[void](Control '管理资源的实例');Action '关闭'}
    if($category -eq '模组'){
        Select-TestChoice '来源' '搜索' 'Modrinth' -SearchMode Hidden
        Select-TestChoice '筛选 Minecraft 版本' '搜索 Minecraft 版本' '1.21.1' -SearchMode Shown
        Select-TestChoice '筛选模组加载器' '搜索' 'Fabric' -SearchMode Hidden
        SetField '搜索模组' 'Fabric API';Action '搜索';[void](Control '查看项目：Fabric API');Start-Sleep -Milliseconds 180;ShotState '05-版本筛选'
    }
    if($category -eq '数据包'){SetField '搜索数据包' 'MelloMons';Action '搜索';$hit=Control '查看项目：MelloMons'}elseif($category -eq '模组'){$hit=Control '查看项目：Fabric API'}else{$hit=Entry '查看项目：'}
    $name=$hit.Current.Name.Substring('查看项目：'.Length)
    if($category -eq '模组'){Action ('想试试：'+$name);[void](Control ('取消收藏：'+$name));Action '想试试的模组';[void](Control '返回目录');Action '返回目录';Action ('取消收藏：'+$name)}
    Click-TestPointAt ('查看项目：'+$name);$fileName=(Entry '查看文件 ').Current.Name;
    if($category -eq '模组'){
        if((Get-TestPickerValue '资源游戏版本') -ne '1.21.1'){throw 'Project did not inherit browse version'}
        if((Get-TestPickerValue '加载器') -ne 'Fabric' -and (Get-TestPickerValue '加载器') -ne 'fabric'){throw 'Project did not inherit browse loader'}
    }
    Click-TestPointAt $fileName
    if($category -eq '数据包'){
        $target=(Get-TestPickerValue '目标实例')
        if($target -ne '下载中心测试实例'){Select-TestChoice '目标实例' '搜索' '下载中心测试实例' -SearchMode Hidden}
        Select-TestChoice '目标世界' '搜索' '霜林乙' -SearchMode Hidden;ShotState '03-世界目标'
        if($LiveFile){Action '确认安装';[void](Control '查看下载任务');[void](Wait-Value {$q=Get-ChildItem "$($seed.game_dir)/saves/霜林乙/datapacks" -File -ErrorAction SilentlyContinue|select -First 1;if($q){$q}} 'file in explicitly selected fixture world' 90);if(Test-Path "$($seed.game_dir)/saves/霜林甲/datapacks"){throw 'wrong world was touched'};[void](Control '核对文件收据');Action '核对文件收据'}
        else{Action '取消'}
    }else{if($category -eq '光影包'){ShotState '04-光影确认'};Action '取消'}
    Action '返回资源目录'
    if((Get-TestPickerValue '筛选 Minecraft 版本') -ne '1.21.1'){throw 'Browse lost version across drill-down or categories'}
    Trace ($category+' / tools / project '+$name+' / release '+$fileName)
 }
 if($LiveFile){Action '已安装资源';Select-TestChoice '管理资源的实例' '搜索' '下载中心测试实例' -SearchMode Hidden;Action '核对文件';Action '停用';[void](Control '启用');Action '启用';[void](Control '停用');Action '移除';Action '取消';Action '移除';Action '确认移除资源';[void](Wait-Value {if(!(Get-ChildItem "$($seed.game_dir)/saves/霜林乙/datapacks" -File)){$true}} 'receipt removal');Action '关闭';Trace 'receipt verify, disable/enable, cancel/confirm removal'}
 Action '分类：下载任务';Action '从链接下载';SetField '下载地址' 'https://example.invalid/preview';Action '核对文件完整性（可选）';[void](Control '来源公布的 SHA-1');Action '取消';Action '返回浏览'
 if((Control '搜索数据包').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -ne 'MelloMons' -or (Get-TestPickerValue '筛选 Minecraft 版本') -ne '1.21.1'){throw 'task return lost criteria'}
 Trace 'opened tasks and returned to saved query and exact version'
 if($PickerBoundary){
     # The same chooser gets its actual list from AppService, not from a fake control.
     foreach($n in 1..13){
        $world=Join-Path $seed.game_dir ('saves/Boundary '+$n.ToString('00'))
        [void](New-Item -Type Directory -Path $world)
        [IO.File]::WriteAllBytes((Join-Path $world 'level.dat'),[byte[]](1))
     }
     foreach($count in 15,16){
        if($count -eq 16){
            $world=Join-Path $seed.game_dir 'saves/Boundary 14'
            [void](New-Item -Type Directory -Path $world)
            [IO.File]::WriteAllBytes((Join-Path $world 'level.dat'),[byte[]](1))
        }
        Click-TestPointAt '查看项目：MelloMons'
        Click-TestPointAt (Entry '查看文件 ').Current.Name
        $target=(Get-TestPickerValue '目标实例')
        if($target -ne '下载中心测试实例'){Select-TestChoice '目标实例' '搜索' '下载中心测试实例' -SearchMode Hidden}
        if($count -eq 15){
            [void](Open-TestPicker '目标世界' '搜索' 'Hidden')
            Start-Sleep -Milliseconds 180;ShotState '06-十五项直接选';Send-TestKeys '{DOWN}';Send-TestKeys '{ENTER}'
            [void](Wait-Value {if((Get-TestPickerValue '目标世界') -like 'Boundary *'){$true}} 'keyboard selection without search')
        }else{
            [void](Open-TestPicker '目标世界' '搜索' 'Shown')
            Start-Sleep -Milliseconds 180;ShotState '07-十六项可搜索';Send-TestKeys '{ESC}'
        }
        Action '取消';Action '返回资源目录'
     }
     Trace 'the same world picker: 15 options no search, keyboard commit; at 16 search visible'
 }
 Write-Output "Verified center routes, real project/release choosers, exact manual creation and task return; live world/receipt cycle: $LiveFile; picker 15/16: $PickerBoundary; $dir"
} catch {ShotState 'failure';throw}finally{Close-Pilot}
