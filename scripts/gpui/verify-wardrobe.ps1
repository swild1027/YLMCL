# Real Windows input and persistence regression. Always create a new profile
# and never send keystrokes or file paths to another application's dialog.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Cli,[Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -ItemType Directory -Path (Join-Path $Scratch ('wardrobe-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data
$real=Join-Path $PSScriptRoot '../../frontend/public/minecraft/26.2/wide/ari.png'
$preview=Join-Path $PSScriptRoot '../../frontend/public/minecraft/alex.png'
$bad=Join-Path $dir '损坏的皮肤.png'
[IO.File]::WriteAllBytes($bad,[byte[]](1,2,3))
& $Cli instance create --data-dir $data --name '衣柜测试实例' --player-name 'WardrobePilot' --version 1.21.1 --json > (Join-Path $dir 'instance.json')
if($LASTEXITCODE){throw 'Cannot create the isolated QA instance'}
$app=Start-Pilot
try{
    $shell=New-Object -ComObject WScript.Shell
    $trigger=Control '打开玩家衣柜'
    if(!$shell.AppActivate($app.Id)){throw 'Cannot activate test window'}
    $trigger.SetFocus()
    if([NativeUiQA]::GetForegroundWindow() -ne $app.MainWindowHandle){throw 'Unexpected active window'}
    $shell.SendKeys('{ENTER}')
    [void](Control '人物三维预览，视角 0°')
    Choose-Path '更换离线皮肤 · 选择 PNG' $real
    $file=Wait-Value {Get-ChildItem "$data/appearances/offline-players" -Filter '*.json' -File -ErrorAction SilentlyContinue|Select-Object -First 1} 'actual skin saved'
    $hash=(Get-FileHash -LiteralPath $file.FullName).Hash
    Invoke-Control '向右旋转';[void](Control '人物三维预览，视角 45°')
    $shell=New-Object -ComObject WScript.Shell
    if(!$shell.AppActivate($app.Id)){throw 'Cannot activate test window'}
    (Control '人物三维预览，视角 45°').SetFocus()
    if([NativeUiQA]::GetForegroundWindow() -ne $app.MainWindowHandle){throw 'Test window lost focus'}
    $shell.SendKeys('{RIGHT}');[void](Control '人物三维预览，视角 60°')
    $shell.SendKeys('{HOME}');[void](Control '人物三维预览，视角 0°')
    Toggle-Control '显示帽子与服装外层';Invoke-Control '复位'
    Choose-Path '更换离线皮肤 · 选择 PNG' $bad
    [void](Wait-Value {
        $ui::FromHandle($app.MainWindowHandle).FindAll($scope,[Windows.Automation.Condition]::TrueCondition)|Where-Object {$_.Current.Name -like '皮肤 PNG：*'}|Select-Object -First 1
    } 'invalid PNG error')
    if((Get-FileHash $file).Hash -ne $hash){throw 'Invalid PNG changed existing local skin'}
    Invoke-Control '预览与导入选项';Toggle-Control '仅在启动器中覆盖人物预览'
    Choose-Path '选择预览 PNG' $preview
    $key=(Get-Content -Raw "$dir/instance.json"|ConvertFrom-Json).id
    $previewFile=Wait-Value {Get-ChildItem "$data/appearances" -File -Recurse -Filter "$key.json" -ErrorAction SilentlyContinue} 'per-instance preview'
    if((Get-FileHash $previewFile).Hash -eq $hash -or (Get-FileHash $file).Hash -ne $hash){throw 'Preview is not isolated from equipped skin'}
    if(!$shell.AppActivate($app.Id)){throw 'Cannot activate test window to dismiss wardrobe'}
    if([NativeUiQA]::GetForegroundWindow() -ne $app.MainWindowHandle){throw 'Unexpected active window after file selection'}
    $shell.SendKeys('{ESC}')
    [void](Wait-Value {if($ui::FocusedElement.Current.Name -eq '打开玩家衣柜'){$true}} 'Escape restored focus to portrait')
    Close-Pilot
    $app=Start-Pilot
    Invoke-Control '打开玩家衣柜';Invoke-Control '预览与导入选项'
    $toggle=(Control '仅在启动器中覆盖人物预览').GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
    if($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::On){throw 'Preview was not restored'}
    $toggle.Toggle()
    [void](Wait-Value {if((Get-Content -Raw "$data/native-desktop/preview-skins.json").Trim() -eq '[]'){$true}} 'return to actual skin')
    Invoke-Control '恢复离线默认造型'
    [void](Wait-Value {if(!(Get-Content $file.FullName -Raw|ConvertFrom-Json).png){$true}} 'reset local skin')
    Invoke-Control 'Close'
    Write-Output "Verified real import, malformed PNG rejection, separate preview, restart, reset, rotation controls and outer-layer action: $dir"
}finally{Close-Pilot}
