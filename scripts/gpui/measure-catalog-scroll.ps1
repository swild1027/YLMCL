# Real native window, fixed logical bounds and a common provider. Counters:
# exposed project buttons, distinct visited rows, process CPU and working set.
# UI Automation and network work are included in the workload; this is not FPS.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Scratch,
      [Parameter(Mandatory)][string]$Output,[int]$MinRows=32)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $Output){throw 'Pass a fresh output filename'}
. (Join-Path $PSScriptRoot native-ui.ps1)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class CatalogProbeBounds {
    [DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int ht,uint flags);
}
"@
$dir=(New-Item -Type Directory -Path (Join-Path $Scratch ('scroll-'+[guid]::NewGuid().ToString('N')))).FullName
$data=Join-Path $dir data
function Rows {
    $root=$ui::FromHandle($app.MainWindowHandle)
    $root.FindAll($scope,[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)) |
        Where-Object { $_.Current.Name -like '查看项目：*' }
}
$app=Start-Pilot
try {
    [void](Control '下载中心')
    $restore=[NativeUiQA]::SetThreadDpiAwarenessContext([IntPtr](-4))
    try {
        $dpi=[CatalogProbeBounds]::GetDpiForWindow($app.MainWindowHandle)
        if(![CatalogProbeBounds]::SetWindowPos($app.MainWindowHandle,[IntPtr]::Zero,75,45,[int](1050*$dpi/96),[int](690*$dpi/96),4)){throw 'Cannot size probe'}
        Invoke-Control '下载中心'
        Click-TestPointAt '模组'
        Select-TestChoice '来源' '搜索' 'Modrinth'
        # Initial render and first page must both settle within the probe.
        $first=Wait-Value { Rows | Where-Object { !$_.Current.IsOffscreen -and !$_.Current.BoundingRectangle.IsEmpty } | Select-Object -First 1 } 'first real project' 30
        $bounds=$first.Current.BoundingRectangle
        $pointx=[int]($bounds.Left+45);$pointy=[int]($bounds.Top+35)
        $at=[IntPtr](($pointy -shl 16) -bor ($pointx -band 65535))
        $wheel=[IntPtr]((-120 -band 65535) -shl 16)
        $seen=[Collections.Generic.HashSet[string]]::new()
        $peak=0;$app.Refresh();$cpuBefore=$app.TotalProcessorTime.TotalMilliseconds
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $samples=0
        for($turn=0;$turn -lt 32;++$turn){
            if($app.HasExited){throw "Probe process exited during scroll: $($app.ExitCode)"}
            for($notch=0;$notch -lt 2;++$notch){
                if(![NativeUiQA]::PostMessage($app.MainWindowHandle,522,$wheel,$at)){throw 'Scroll message not delivered'}
                Start-Sleep -Milliseconds 21
            }
            Start-Sleep -Milliseconds 125
            $current=@(Rows);$peak=[Math]::Max($peak,$current.Count);$samples++
            foreach($row in $current){
                $r=$row.Current.BoundingRectangle
                if(!$row.Current.IsOffscreen -and $r.Height -gt 3){[void]$seen.Add($row.Current.Name)}
            }
        }
        $clock.Stop();$app.Refresh()
        if($seen.Count -lt $MinRows){throw "Only saw $($seen.Count) distinct project rows; need $MinRows. Do not infer paging or list size."}
        $stats=[ordered]@{
            exeSha256=(Get-FileHash -LiteralPath $Exe).Hash; dpi=$dpi
            samples=$samples; distinctVisited=$seen.Count; peakExposedProjectButtons=$peak
            workloadWallMs=[Math]::Round($clock.Elapsed.TotalMilliseconds)
            processCpuMs=[Math]::Round($app.TotalProcessorTime.TotalMilliseconds-$cpuBefore)
            sampledWorkingSetMiB=[Math]::Round($app.WorkingSet64/1MB,1)
        }
        $stats|ConvertTo-Json|Tee-Object -FilePath $Output
    }finally{if($restore -ne [IntPtr]::Zero){[void][NativeUiQA]::SetThreadDpiAwarenessContext($restore)}}
}finally{Close-Pilot}
