# One-run VSS measurement broker; run in an elevated PowerShell only for the experiment.
# No service installation, mounts, ACL changes, Java execution or global VSS configuration.
param([Parameter(Mandatory)][ValidatePattern('^[A-Z]:$')][string]$Volume,
      [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$RunId)
$ErrorActionPreference = 'Stop'
$admin = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$admin.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'Run this probe in an elevated PowerShell.' }
$drive = Get-Volume -DriveLetter $Volume[0]
if ($drive.FileSystem -ne 'NTFS' -or $drive.SizeRemaining -lt 12GB) { throw 'Test requires NTFS and 12 GiB of headroom.' }
$volumeId = (Get-CimInstance Win32_Volume -Filter "DriveLetter='$Volume'").DeviceID
function Read-Shadows { @(Get-CimInstance Win32_ShadowCopy | Where-Object VolumeName -eq $volumeId) }
if (Read-Shadows) { throw 'Existing shadows on test volume; leaving them untouched.' }
# The coordinator owns an unprivileged pipe. The administrator client grants no impersonation.
$pipe = [IO.Pipes.NamedPipeClientStream]::new(".", "ylmcl-vss-$RunId", [IO.Pipes.PipeDirection]::InOut, [IO.Pipes.PipeOptions]::Asynchronous, [Security.Principal.TokenImpersonationLevel]::Anonymous)
$owned = $null
function Release-Owned {
  if ($null -ne $script:owned) {
    $obj = Get-CimInstance Win32_ShadowCopy -Filter "ID='$script:owned'"
    if ($obj) {
      if ($obj.VolumeName -ne $volumeId -or $obj.ID -ne $script:owned) {throw 'Shadow identity mismatch'}
      Remove-CimInstance -InputObject $obj -ErrorAction Stop
    }
    $script:owned=$null
  }
}
try {
  Write-Output "Waiting for the isolated benchmark ($Volume). Close with Ctrl+C."
  $pipe.Connect(600000)
  $reader=[IO.StreamReader]::new($pipe); $writer=[IO.StreamWriter]::new($pipe,[Text.UTF8Encoding]::new($false));$writer.AutoFlush=$true
  $count=0
  while($true){
    $line=$reader.ReadLineAsync()
    $timeout=if($owned){120000}else{600000}
    if(!$line.Wait($timeout)){throw 'Timed out; releasing this probe shadow'}
    $op=$line.Result
    if(!$op -or $op -eq 'quit'){break}
    switch($op){
      'make' {
        if($owned -or ++$count -gt 14){throw 'Snapshot budget exceeded'}
        if((Read-Shadows) -or (Get-Volume -DriveLetter $Volume[0]).SizeRemaining -lt 12GB){throw 'Volume no longer suitable'}
        $r=Invoke-CimMethod -ClassName Win32_ShadowCopy -MethodName Create -Arguments @{Volume=($Volume+'\');Context='ClientAccessible'}
        if($r.ReturnValue -ne 0){throw "VSS create returned $($r.ReturnValue)"}
        $owned=$r.ShadowID
        $shadow=Get-CimInstance Win32_ShadowCopy -Filter "ID='$owned'"
        if(!$shadow -or $shadow.VolumeName -ne $volumeId){throw 'Created shadow unavailable'}
        $writer.WriteLine((@{device=$shadow.DeviceObject;id=$owned}|ConvertTo-Json -Compress))
      }
      'drop' { Release-Owned; $writer.WriteLine('{"released":true}') }
      'usage' {
        $used=@(Get-CimInstance Win32_ShadowStorage |Where-Object {$_.Volume.DeviceID -eq $volumeId} | ForEach-Object UsedSpace)
        $writer.WriteLine((@{usedBytes=if($used.Count){[long](($used |Measure-Object -Sum).Sum)}else{$null}}|ConvertTo-Json -Compress))
      }
      default {throw 'Unknown benchmark verb'}
    }
  }
} finally { try {Release-Owned} finally {$pipe.Dispose()} }
