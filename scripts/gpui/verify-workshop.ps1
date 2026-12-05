# Confirmed maintenance/restore only ever target one new disposable loopback server.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$SuiteZip,[Parameter(Mandatory)][string]$ServerJar,[Parameter(Mandatory)][string]$ExistingEula,[Parameter(Mandatory)][string]$Java,[Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
. (Join-Path $PSScriptRoot workshop-point-step.ps1)
if(!(Select-String -LiteralPath $ExistingEula -Pattern '^\s*eula\s*=\s*true\s*$' -Quiet)){throw 'Use a previously accepted test EULA'}
$dir=(New-Item -ItemType Directory (Join-Path $Scratch ('workshop-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data;$root=(New-Item -ItemType Directory (Join-Path $dir '北岸测试服')).FullName
Copy-Item -LiteralPath $ServerJar -Destination (Join-Path $root 'server.jar');Copy-Item -LiteralPath $ExistingEula -Destination (Join-Path $root 'eula.txt')
$socket=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0);$socket.Start();$port=$socket.LocalEndpoint.Port;$socket.Stop()
$props=Join-Path $root server.properties
[IO.File]::WriteAllText($props,"# keep this note`r`nserver-ip=127.0.0.1`r`nserver-port=$port`r`nlevel-name=qa-world`r`nmax-players=1`r`nview-distance=3`r`nsimulation-distance=3`r`nenable-rcon=false`r`nenable-query=false`r`nmotd=North bank`r`n")
$before=(Get-FileHash -LiteralPath $props).Hash;$started=$false;$app=Start-Pilot @('--server-console')
function InputValue([string]$Name,[string]$Value){$p=(Control $Name).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern);$p.SetValue($Value);[void](Wait-Value {if($p.Current.Value -ceq $Value){$true}} "input $Name")}
function Assert-OwnedServer {
 $all=@(Get-Content -Raw -LiteralPath "$data/server-suite/data/instances.json"|ConvertFrom-Json)
 $physical=(Get-Item -LiteralPath $root -Force)
 if($all.Count -ne 1 -or $all[0].id -ne $id -or ([string]$all[0].root).Replace('\\?\','') -ne $physical.FullName -or $physical.Parent.FullName -ne $dir -or ($physical.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Refusing to operate on any server outside this unique QA fixture'}
}
function FindButton([string]$prefix){Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindAll($scope,([Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)))|Where-Object {$_.Current.Name.StartsWith($prefix) -and $_.Current.IsEnabled}|Select-Object -First 1} $prefix}
try{
 Choose-Path '载入服主套件' $SuiteZip;Choose-Path '接入本机服务器' $root -Folder
 Invoke-Control '配置与扩展';Invoke-Control '启动参数';Choose-Path '选择 Java 可执行文件' $Java
 $id=(Get-Content "$data/server-suite/data/instances.json" -Raw|ConvertFrom-Json)[0].id
 [void](Wait-Value {if(Test-Path "$data/server-suite/data/servers/$id/preferences.json"){(Get-Content "$data/server-suite/data/servers/$id/preferences.json" -Raw|ConvertFrom-Json).java}} 'setup persisted')
 Invoke-Control '备份';Invoke-Control '整服备份';Invoke-Control '创建备份';$mark=(FindButton '选择备份 ').Current.Name
 Invoke-Control '配置与扩展';InputValue 'motd' 'North bank revised'
 Invoke-Control '保存到维护草稿';[void](Wait-Value {if(Test-Path "$data/server-suite/data/servers/$id/maintenance/pending.json"){(Get-Content -Raw "$data/server-suite/data/servers/$id/maintenance/pending.json").Contains('North bank revised')}} 'staged text in manager')
 if((Get-FileHash $props).Hash -ne $before){throw 'Staging wrote the live config'}
 Write-Output "Staged; live file unchanged"
 Invoke-Control '查看待执行改动';Invoke-Control '对照文件内容…';Invoke-Control '预览本次维护';[void](Control '确认执行维护')
 if((Get-FileHash $props).Hash -ne $before){throw 'Preview changed the live config'}
 Write-Output 'Preview checked; about to confirm maintenance on isolated server'
 Assert-OwnedServer;$started=$true;Invoke-Control '确认执行维护';[void](Wait-Value {if((Get-Content $props -Raw).Contains('motd=North bank revised')){$true}} 'staged config applied' 70)
 Invoke-Control '运行';[void](Wait-Value {try{(Control '保存并停服')}catch{} } 'server started after maintenance' 90);Invoke-Control '保存并停服';[void](Wait-Value {try{(Control '启动服务器')}catch{}} 'stopped' 75);$started=$false
 Write-Output 'New value on disk, served then stopped; selecting original full snapshot'
 Invoke-Control '备份';Invoke-Control '整服备份';Invoke-Control $mark;Invoke-Control '恢复到「北岸测试服」…';Toggle-Control '仅恢复配置与 Mod';[void](Control '确认恢复')
 $prior=(Get-FileHash $props).Hash
 Invoke-Control '取消';[void](Wait-Value {if(!$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ui::NameProperty,'仅恢复配置与 Mod'))){$true}} 'preview closed')
 if((Get-FileHash $props).Hash -ne $prior){throw 'Cancel restored a file'}
 Invoke-Control '恢复到「北岸测试服」…';Toggle-Control '仅恢复配置与 Mod';Assert-OwnedServer;Invoke-Control '确认恢复'
 [void](Wait-Value {if((Get-FileHash $props).Hash -eq $before){$true}} 'scoped restore of only the owned server' 65)
 Confirm-FixtureWorldRoundtrip
 Write-Output "Passed: draft and preview preserve source; signed maintenance launches, saves and stops; scoped preview/cancel and confirmed backup restore ($dir)"
}finally{
 if($started -and !$app.HasExited){try{Invoke-Control '运行';Invoke-Control '保存并停服';[void](Control '启动服务器')}catch{Write-Warning "Check owned QA server $root : $_"}}
 Write-Output "Fixture: $dir";Close-Pilot
}
