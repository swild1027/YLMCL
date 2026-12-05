# Only uses new offline accounts in a newly created profile; no real credentials
# or device login are required. Read back the engine's index, not just the UI.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Cli,[Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference='Stop';. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('account-flow-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data;$nick='林间生存 · 账号验收';$r=(& $Cli instance create --data-dir $data --name $nick --version 1.20.1 --json)|ConvertFrom-Json
if(!$r.id){throw 'QA instance missing'}
$doc=Join-Path $data ('instances/'+$r.id+'/instance.json');$index=Join-Path $data 'auth/accounts.json'
function IndexState { if(Test-Path -LiteralPath $index){Get-Content -Raw -LiteralPath $index|ConvertFrom-Json} }
function SetField([string]$Name,[string]$Value){$p=(Control $Name).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern);$p.SetValue($Value);[void](Wait-Value {if($p.Current.Value -ceq $Value){$true}} "input $Name")}
function ButtonGone([string]$Name){[void](Wait-Value {if(!$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name))){$true}} "closed: $Name")}
$app=Start-Pilot
try{
 Invoke-Control '账号与启动身份';[void](Control '添加离线账号')
 foreach($name in 'BirchPilot','RiverPilot'){Invoke-Control '添加离线账号';SetField '离线玩家名' $name;Invoke-Control '添加并设为默认'
   [void](Wait-Value {$v=IndexState;if($v.selected_account_id -and @($v.accounts|Where-Object {$_.player_name -eq $name -and $_.account_id -eq $v.selected_account_id}).Count -eq 1){$true}} "persisted default: $name")
   [void](Control "选择账号 $name · 离线身份 · 当前默认")}
 Invoke-Control '使用实例身份';[void](Wait-Value {$v=IndexState;if($v -and !$v.selected_account_id -and @($v.accounts).Count -eq 2){$true}} 'explicit inherit')
 Invoke-Control '选择账号 BirchPilot · 离线身份';[void](Control '选择账号 BirchPilot · 离线身份 · 当前默认')
 Invoke-Control '移除账号 BirchPilot · 离线身份';Invoke-Control '保留';ButtonGone '确认移除'
 if(@((IndexState).accounts).Count -ne 2){throw 'Keep removed an account'}
 Invoke-Control '移除账号 BirchPilot · 离线身份';Invoke-Control '确认移除';[void](Wait-Value {$v=IndexState;if($v -and !$v.selected_account_id -and @($v.accounts).Count -eq 1 -and $v.accounts[0].player_name -eq 'RiverPilot'){$true}} 'removal cleared only the target')
 Invoke-Control '选择账号 RiverPilot · 离线身份';[void](Control '选择账号 RiverPilot · 离线身份 · 当前默认');Invoke-Control '关闭';ButtonGone '添加离线账号'
 Invoke-Control '当前身份与外观';Invoke-Control '账号管理';[void](Control '选择账号 RiverPilot · 离线身份 · 当前默认')
 Invoke-Control '关闭';ButtonGone '添加离线账号'
 Invoke-Control '管理实例';Invoke-Control '设置';[void](Control '版本登录方式')
 Focus-TestControl '版本登录方式';Send-TestKeys '{ENTER}';[void](Control '搜索');Click-TestPointAt '离线登录';[void](Wait-Value {if((Control '版本登录方式').GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -eq '离线登录'){$true}} 'selected scoped policy');Invoke-Control '保存登录方式';[void](Wait-Value {if((gc -Raw $doc|ConvertFrom-Json).settings.login -eq 'offline'){$true}} 'instance policy stored')
 if(!(IndexState).selected_account_id){throw 'Instance override changed global default'}
 Write-Output "Passed: two independent saved identities, fallback, keep/remove, wardrobe handoff, scoped login preference ($dir)"
}finally{Close-Pilot}
