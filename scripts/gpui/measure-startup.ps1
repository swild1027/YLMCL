# Compare actual native windows. Use equivalent isolated copies, never a live profile.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$GpuiExe,[Parameter(Mandatory)][string]$WebExe,
  [Parameter(Mandatory)][string]$GpuiData,[Parameter(Mandatory)][string]$WebData,
  [Parameter(Mandatory)][string]$WebProfile,[Parameter(Mandatory)][string]$OutputFile,
  [ValidateRange(1,30)][int]$Runs=5, [switch]$IncludePortrait, [ValidateSet('Player','Operator')][string]$Workspace='Player'
)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
if($IncludePortrait){
    Add-Type -AssemblyName System.Drawing
    Add-Type @"
using System;using System.Runtime.InteropServices;using System.Drawing;
public class PortraitTiming {
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rectangle r);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
}
"@ -ReferencedAssemblies 'System.Drawing.Primitives'
    [void][PortraitTiming]::SetThreadDpiAwarenessContext([IntPtr](-4))
}
function Test-Painted($Element,[IntPtr]$Handle){
    # This is a sampling endpoint for a known, contrasting equipped skin, not
    # an image-quality assertion. Exclude the focus/hover border and label.
    $rect=[Drawing.Rectangle]::Empty
    if(![PortraitTiming]::GetWindowRect($Handle,[ref]$rect)){throw 'Cannot measure window.'}
    $b=$Element.Current.BoundingRectangle
    if($b.IsEmpty -or $b.Width -lt 20 -or $b.Height -lt 40){return $false}
    $bitmap=[Drawing.Bitmap]::new($rect.Width-$rect.X,$rect.Height-$rect.Y)
    try {
        $graphics=[Drawing.Graphics]::FromImage($bitmap);$dc=$graphics.GetHdc()
        try{if(![PortraitTiming]::PrintWindow($Handle,$dc,2)){throw 'Window capture failed.'}}
        finally{$graphics.ReleaseHdc($dc);$graphics.Dispose()}
        $x=[int]($b.Left-$rect.Left);$y=[int]($b.Top-$rect.Top)
        if($x -lt 0 -or $y -lt 0 -or $x+$b.Width -gt $bitmap.Width+1 -or $y+$b.Height -gt $bitmap.Height+1){return $false}
        $bg=$bitmap.GetPixel($x+6,$y+6)
        $painted=0;$total=0
        for($i=0.28;$i -le 0.73;$i+=0.03){for($j=0.15;$j -le 0.85;$j+=0.04){
            $color=$bitmap.GetPixel($x+[int]($i*$b.Width),$y+[int]($j*$b.Height));$total++
            if(([Math]::Abs([int]$color.R-$bg.R)+[Math]::Abs([int]$color.G-$bg.G)+[Math]::Abs([int]$color.B-$bg.B)) -gt 40){$painted++}
        }}
        return $painted -gt 0.22*$total
    }finally{$bitmap.Dispose()}
}
$GpuiData=(Resolve-Path -LiteralPath $GpuiData).Path
$WebData=(Resolve-Path -LiteralPath $WebData).Path
if($GpuiData -eq $WebData){throw 'Provide separate copies of equivalent QA data.'}
if(Test-Path -LiteralPath $OutputFile){throw 'Choose a new output path.'}
if($Workspace -eq 'Operator' -and $IncludePortrait){throw 'Server-only startup has no player portrait.'}
$readyName=if($Workspace -eq 'Operator'){'启动服务器'}else{'启动游戏'}
function Comparable-Path([string]$Path){
    if($Path.StartsWith('\\?\UNC\',[StringComparison]::OrdinalIgnoreCase)){return '\\'+$Path.Substring(8)}
    if($Path.StartsWith('\\?\')){return $Path.Substring(4)}
    return $Path
}
function Descendants($Roots,$Processes){
    $seen=@($Roots|Select-Object -Unique);$front=$seen
    while($front.Count){
        $found=@($Processes|Where-Object {$_.ParentProcessId -in $front -and $_.ProcessId -notin $seen}|ForEach-Object ProcessId)
        $seen+=$found;$front=$found
    }
    $seen
}
$results=@()
foreach($round in 1..$Runs) {
  $lanes=if ($round%2) {@('gpui','web')} else {@('web','gpui')}
  foreach($lane in $lanes){
    $exe=if ($lane -eq 'gpui') {$GpuiExe} else {$WebExe}
    $args0=if($lane -eq 'gpui') {@('--data-dir',$GpuiData)}else{@("--data-dir=$WebData","--webview-data-dir=$WebProfile")}
    $manager=$null;$preexisting=$null
    if($Workspace -eq 'Operator'){
      $args0+=@('--server-console')
      $profile=if($lane -eq 'gpui'){$GpuiData}else{$WebData}
      $digest=(Get-Content -Raw -LiteralPath (Join-Path $profile 'server-suite/program/current')).Trim()
      if($digest -notmatch '^[a-f0-9]{64}$'){throw 'Invalid QA suite pointer'}
      $manager=(Resolve-Path -LiteralPath (Join-Path $profile "server-suite/program/$digest/ylmcl-server-suite.exe")).ProviderPath
      $preexisting=[bool](Get-CimInstance Win32_Process -Filter "Name='ylmcl-server-suite.exe'"|Where-Object {(Comparable-Path $_.ExecutablePath) -eq (Comparable-Path $manager)})
    }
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
            $name=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::NameProperty,$readyName)
            $node=$root.FindFirst([Windows.Automation.TreeScope]::Descendants,$name)
            if($node -and $node.Current.IsEnabled -and $node.Current.ControlType -eq [Windows.Automation.ControlType]::Button){$btn=$node}
          }catch [System.Windows.Automation.ElementNotAvailableException] {}
        }
        if(!$btn){Start-Sleep -Milliseconds 30}
      }
      if(!$btn){throw "No enabled $readyName button ($lane): $($proc.MainWindowTitle)"}
      $ready=$sw.ElapsedMilliseconds
      $portraitMs=$null
      if($IncludePortrait){
        $buttons=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ControlTypeProperty,[Windows.Automation.ControlType]::Button)
        while($sw.Elapsed.TotalSeconds -lt 35){
            $el=$root.FindAll([Windows.Automation.TreeScope]::Descendants,$buttons)|Where-Object {$_.Current.Name -eq '打开玩家衣柜' -or $_.Current.Name -like '预览玩家*的皮肤'}|Select-Object -First 1
            if($el -and (Test-Painted $el $handle)){$portraitMs=$sw.ElapsedMilliseconds;break}
            Start-Sleep -Milliseconds 35
        }
        if($null -eq $portraitMs){throw "No painted equipped portrait observed: $lane"}
      }
      Start-Sleep -Milliseconds 1800
      $all=Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name,ExecutablePath
      $ids=@(Descendants @($proc.Id) $all);$suiteIds=@()
      if($manager){
        $managerPid=@($all|Where-Object {(Comparable-Path $_.ExecutablePath) -eq (Comparable-Path $manager)}|ForEach-Object ProcessId)
        if($managerPid.Count -ne 1){throw "Expected one signed QA manager: $lane"}
        $suiteIds=@(Descendants $managerPid $all)
        if($all|Where-Object {$_.ProcessId -in $suiteIds -and $_.Name -in 'java.exe','javaw.exe'}){throw 'Server benchmark requires stopped servers'}
        $ids=@(($ids+$suiteIds)|Select-Object -Unique)
      }
      $tree=Get-Process -Id $ids -ErrorAction SilentlyContinue
      $results += [pscustomobject]@{round=$round;lane=$lane;workspace=$Workspace;ready_ms=$ready;painted_portrait_ms=$portraitMs;working_set_mib=[math]::Round(($tree|Measure-Object WorkingSet64 -Sum).Sum/1MB,1);private_mib=[math]::Round(($tree|Measure-Object PrivateMemorySize64 -Sum).Sum/1MB,1);processes=$tree.Count;manager_was_running=$preexisting;manager_processes=$suiteIds.Count}
      $results|ConvertTo-Json|Set-Content -LiteralPath $OutputFile
    }finally{
      $proc.Refresh();if(!$proc.HasExited){[void]$proc.CloseMainWindow();if(!$proc.WaitForExit(8000)){throw "Pilot did not exit normally: $lane pid $($proc.Id)"}}
    }
  }
}
$results|Format-Table
