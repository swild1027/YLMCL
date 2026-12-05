# One real, bounded smoke: stable instance assignment + guarded removal of only
# this run's own runtime copy. The source JVM and all existing instances remain untouched.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Cli,[Parameter(Mandatory)][string]$JavaRoot,[Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference='Stop';. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('java-flow-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data;$sample=Join-Path $dir '一次性运行库';$src=Get-Item -LiteralPath $JavaRoot
if(!$src.PSIsContainer -or !$src.FullName -or ($src.Attributes -band [IO.FileAttributes]::ReparsePoint) -or !(Test-Path -LiteralPath (Join-Path $src.FullName 'bin/java.exe') -PathType Leaf)){throw 'Supply a physical standalone JRE folder'}
if(Get-ChildItem -LiteralPath $src.FullName -Recurse -Force -Attributes ReparsePoint){throw 'Do not follow reparse points in the test runtime'}
Copy-Item -LiteralPath $src.FullName -Destination $sample -Recurse
$fixture=Join-Path $sample 'bin/java.exe';$nick='林间生存 · Java 验收'
$r=(& $Cli instance create --data-dir $data --name $nick --version 1.20.1 --json)|ConvertFrom-Json
if(!$r.id){throw 'Fresh instance not created'}
$doc=Join-Path $data ('instances/'+$r.id+'/instance.json')
function CurrentRule { (Get-Content -Raw -LiteralPath $doc|ConvertFrom-Json).settings.java }
$app=Start-Pilot
try{
 Invoke-Control 'Java 环境';[void](Control '重新扫描')
 Choose-Path '添加 Java' $fixture
 $rm=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindAll($scope,([Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)))|Where-Object {$_.Current.Name.StartsWith('删除 Java ') -and $_.Current.Name.EndsWith($fixture,[StringComparison]::OrdinalIgnoreCase)}|Select-Object -First 1} 'fixture runtime row'
 $rmName=$rm.Current.Name; $selector="$nick 的 Java";Focus-TestControl $selector;Send-TestKeys '{ENTER}'
 $q=Control '搜索';$q.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue('一次性运行库')
 [void](Wait-Value {$root=$ui::FromHandle($app.MainWindowHandle);$opts=@($root.FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::ListItem))|Where-Object {$_.Current.Name});if($opts.Count -eq 1){$true}} 'single filtered fixture runtime')
 Send-TestKeys '{ENTER}';[void](Wait-Value {$j=CurrentRule;if($j.kind -eq 'path' -and $j.path.EndsWith($fixture,[StringComparison]::OrdinalIgnoreCase)){$true}} 'instance pin saved')
 Invoke-Control $rmName
 [void](Control ("确认删除安装目录："+$sample+"；固定使用："+$nick));Invoke-Control '取消'
 [void](Wait-Value {if(!$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ui::NameProperty,('确认删除安装目录：'+$sample+'；固定使用：'+$nick)))){$true}} 'preview dismissed')
 if(!(Test-Path -LiteralPath $fixture -PathType Leaf)){throw 'Cancel touched the runtime'}
 Invoke-Control ("打开 "+$nick+" 的版本设置");[void](Control 'Java 选择方式');Invoke-Control '恢复跟随启动器';Invoke-Control '保存启动选项'
 [void](Wait-Value {$j=CurrentRule;if(!$j -or $j.kind -eq 'auto'){$true}} 'inheritance restored')
 Invoke-Control '返回 Java 环境'
 # Never confirm by matching only a vendor or version. Recheck physical location, no links, exact button and exact engine preview.
 $resolved=(Resolve-Path -LiteralPath $sample).ProviderPath
 if([IO.Path]::GetDirectoryName($resolved) -ne $dir -or (Get-Item -LiteralPath $sample).Attributes -band [IO.FileAttributes]::ReparsePoint -or (Get-ChildItem -LiteralPath $sample -Recurse -Force -Attributes ReparsePoint)){throw 'Fixture is no longer contained in this run'}
 Invoke-Control $rmName;Invoke-Control ("确认删除安装目录："+$resolved);[void](Wait-Value {!(Test-Path -LiteralPath $sample)} 'only QA runtime deleted')
 if(!(Test-Path -LiteralPath (Join-Path $src.FullName 'bin/java.exe'))){throw 'Source runtime missing'}
 Invoke-Control '下载 Java';[void](Control '主版本');Invoke-Control '高级选项';[void](Control '包类型');[void](Control '发布渠道')
 Write-Output "Passed: local add, per-instance pin and inheritance, preview/cancel, checked disposable deletion, release filters ($dir)"
}finally{Close-Pilot}
