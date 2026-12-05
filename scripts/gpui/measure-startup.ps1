# Compare actual native windows. Use equivalent isolated copies, never a live profile.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$GpuiExe,[Parameter(Mandatory)][string]$WebExe,
  [Parameter(Mandatory)][string]$GpuiData,[Parameter(Mandatory)][string]$WebData,
  [Parameter(Mandatory)][string]$WebProfile,[Parameter(Mandatory)][string]$OutputFile,
  [ValidateRange(1,30)][int]$Runs=5
)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$GpuiData=(Resolve-Path -LiteralPath $GpuiData).Path
$WebData=(Resolve-Path -LiteralPath $WebData).Path
if($GpuiData -eq $WebData){throw 'Provide separate copies of equivalent QA data.'}
if(Test-Path -LiteralPath $OutputFile){throw 'Choose a new output path.'}
$results=@()
foreach($round in 1..$Runs) {
  $lanes=if ($round%2) {@('gpui','web')} else {@('web','gpui')}
  foreach($lane in $lanes){
    $exe=if ($lane -eq 'gpui') {$GpuiExe} else {$WebExe}
    $args0=if($lane -eq 'gpui') {@('--data-dir',$GpuiData)}else{@("--data-dir=$WebData","--webview-data-dir=$WebProfile")}
    $start=[Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $exe).Path)
    $start.UseShellExecute=$false
    foreach($arg in $args0){$start.ArgumentList.Add($arg)}
    $sw=[Diagnostics.Stopwatch]::StartNew()
    $proc=[Diagnostics.Process]::Start($start)
    try {
      $btn=$null
      while($sw.Elapsed.TotalSeconds -lt 35 -and !$btn) {
        $proc.Refresh();$handle=$proc.MainWindowHandle
        if($handle -ne 0){
          try {
            $root=[Windows.Automation.AutomationElement]::FromHandle($handle)
            $name=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,'启动游戏')
            $node=$root.FindFirst([Windows.Automation.TreeScope]::Descendants,$name)
            if($node -and $node.Current.IsEnabled -and $node.Current.ControlType -eq [Windows.Automation.ControlType]::Button){$btn=$node}
          }catch [System.Windows.Automation.ElementNotAvailableException] {}
        }
        if(!$btn){Start-Sleep -Milliseconds 30}
      }
      if(!$btn){throw "No enabled launch button ($lane): $($proc.MainWindowTitle)"}
      $ready=$sw.ElapsedMilliseconds
      Start-Sleep -Milliseconds 1800
      $all=Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name
      $ids=@($proc.Id);$front=@($proc.Id)
      while($front.Count){$new=@($all | Where-Object {$_.ParentProcessId -in $front -and $_.ProcessId -notin $ids}|ForEach-Object ProcessId);$ids+=$new;$front=$new}
      $tree=Get-Process -Id $ids -ErrorAction SilentlyContinue
      $results += [pscustomobject]@{round=$round;lane=$lane;ready_ms=$ready;working_set_mib=[math]::Round(($tree|Measure-Object WorkingSet64 -Sum).Sum/1MB,1);private_mib=[math]::Round(($tree|Measure-Object PrivateMemorySize64 -Sum).Sum/1MB,1);processes=$tree.Count}
      $results|ConvertTo-Json|Set-Content -LiteralPath $OutputFile
    }finally{
      $proc.Refresh();if(!$proc.HasExited){[void]$proc.CloseMainWindow();if(!$proc.WaitForExit(8000)){throw "Pilot did not exit normally: $lane pid $($proc.Id)"}}
    }
  }
}
$results|Format-Table
