# One small file served from loopback to a new directory. A matching receipt
# is required before removing just the history record; never delete the file.
[CmdletBinding()]param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Scratch)
$ErrorActionPreference='Stop';. (Join-Path $PSScriptRoot native-ui.ps1)
$dir=(New-Item -Type Directory -Path (Join-Path $Scratch ('link-flow-'+[guid]::NewGuid().ToString('N')))).FullName;$data=Join-Path $dir data;$dest=(New-Item -Type Directory -Path (Join-Path $dir '接收目录')).FullName
$body='YLMCL local download confirmation';$bytes=[Text.Encoding]::UTF8.GetBytes($body);$sha=[Convert]::ToHexString([Security.Cryptography.SHA1]::HashData($bytes)).ToLowerInvariant()
$server=Start-ThreadJob -ArgumentList $body,$dir -ScriptBlock {param($body,$dir)
 $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0);$listener.Start();try{
   Write-Output $listener.LocalEndpoint.Port;$bytes=[Text.Encoding]::UTF8.GetBytes($body)
   while(!(Test-Path -LiteralPath (Join-Path $dir "stop-fixture"))){if(!$listener.Pending()){Start-Sleep -Milliseconds 25;continue};$client=$listener.AcceptTcpClient();try{$stream=$client.GetStream();$reader=[IO.StreamReader]::new($stream);$first=$reader.ReadLine();while($reader.ReadLine()){}
     $header=[Text.Encoding]::ASCII.GetBytes("HTTP/1.1 200 OK`r`nContent-Type: application/octet-stream`r`nContent-Length: $($bytes.Length)`r`nConnection: close`r`n`r`n");$stream.Write($header);if(!$first.StartsWith('HEAD ')){$stream.Write($bytes)}
   }finally{$client.Dispose()}}
 }finally{$listener.Stop()}
}
function Edit([string]$Label,[string]$Value){$el=Wait-Value {$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,[Windows.Automation.AndCondition]::new([Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Label),[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Edit)))} $Label;$el.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($Value)}
$app=$null
try{
 $port=Wait-Value {Receive-Job $server -Keep|select -First 1} 'QA loopback server';$app=Start-Pilot
 Invoke-Control '下载任务';Invoke-Control '从链接下载';Edit '下载地址' "http://127.0.0.1:$port/fixture.bin";Edit '保存文件夹' $dest;Invoke-Control '核对文件完整性（可选）';Edit '来源公布的 SHA-1' $sha;Invoke-Control '开始下载'
 $fact=Wait-Value {Get-ChildItem "$data/acquisition/tasks" -File -Filter '*.json' -EA SilentlyContinue|%{$s=(gc -Raw $_.FullName|ConvertFrom-Json).facts;if($s.state -eq 'failed'){throw $s.error.message};if($s.state -eq 'succeeded' -and $s.result.verification -eq 'provided_checksum'){$s}}|select -First 1} 'committed link receipt' 40
 $file=Join-Path $dest 'fixture.bin';if((Get-FileHash -LiteralPath $file -Algorithm SHA1).Hash -ne $sha){throw 'Wrong output bytes'}
 Invoke-Control '移除任务记录';Invoke-Control '保留记录';[void](Control '移除任务记录');Invoke-Control '移除任务记录';Invoke-Control '确认移除记录'
 [void](Wait-Value {if(!(Test-Path -LiteralPath (Join-Path "$data/acquisition/tasks" ($fact.task_id+'.json')))){$true}} 'history dismissed')
 if((Get-FileHash -LiteralPath $file -Algorithm SHA1).Hash -ne $sha){throw 'Record dismissal changed the downloaded file'}
 Write-Output "Passed: local URL through normal form, committed SHA-1 receipt, keep/dismiss without deleting bytes ($dir)"
}finally{
    try { if($app){Close-Pilot} }
    finally {
        [IO.File]::WriteAllText((Join-Path $dir "stop-fixture"),"stop")
        if(!(Wait-Job $server -Timeout 5)){Stop-Job $server}
        Remove-Job $server
    }
}
