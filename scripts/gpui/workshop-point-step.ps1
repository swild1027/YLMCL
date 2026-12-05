# Called only for the newly created local fixture in verify-workshop.ps1.
# Never accepts a world path from the UI or a pre-existing server list.
function Confirm-FixtureWorldRoundtrip {
 $registered=@(Get-Content -Raw -LiteralPath "$data/server-suite/data/instances.json"|ConvertFrom-Json)
 $owned=[IO.Path]::GetFullPath((Join-Path $dir '北岸测试服'));$registeredRoot=([string]$registered[0].root) -replace '^\\\\\?\\',''
 if($registered.Count -ne 1 -or $registeredRoot -ne $owned -or $root -ne $owned){throw 'World test requires its single freshly registered fixture'}
 $world=Get-Item -LiteralPath (Join-Path $owned 'qa-world') -Force
 if(!$world.PSIsContainer -or $world.Parent.FullName -ne $owned -or ($world.Attributes -band [IO.FileAttributes]::ReparsePoint) -or !(Test-Path -LiteralPath (Join-Path $world.FullName level.dat) -PathType Leaf)){throw 'Not the owned physical test world'}
 $token=[guid]::NewGuid().ToString('N');$marker=Join-Path $world.FullName ('gpui-'+$token+'.txt');$fs=[IO.File]::Open($marker,'CreateNew','Write','None');try{$v=[Text.Encoding]::UTF8.GetBytes('before-'+$token);$fs.Write($v)}finally{$fs.Dispose()}
 $old=(Get-FileHash -LiteralPath $marker).Hash;$settings=(Get-FileHash -LiteralPath $props).Hash
 Invoke-Control '世界回退点';InputValue '回退点名称（可选）' ('实机回退 '+$token.Substring(0,8));Invoke-Control '创建世界回退点'
 [void](Wait-Value {try{Control '回到这个时间点…'}catch{}} 'point stored on owned server' 55)
 [IO.File]::WriteAllText($marker,'after-'+$token);$changed=(Get-FileHash -LiteralPath $marker).Hash
 Invoke-Control '回到这个时间点…';[void](Control '确认回退');Invoke-Control '取消'
 [void](Wait-Value {if(!$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.PropertyCondition]::new($ui::NameProperty,'确认回退'))){$true}} 'point preview dismissed')
 if((Get-FileHash -LiteralPath $marker).Hash -ne $changed){throw 'Opening or canceling a point overwrote the world'}
 Invoke-Control '回到这个时间点…';Invoke-Control '确认回退'
 [void](Wait-Value {if((Test-Path -LiteralPath $marker) -and (Get-FileHash -LiteralPath $marker).Hash -eq $old){$true}} 'confirmed world restored original marker' 70)
 if((Get-FileHash -LiteralPath $props).Hash -ne $settings){throw 'World rollback touched unrelated server config'}
 Write-Output "Passed: world point preview/cancel and confirmed world-only rollback ($marker)"
}
