# Normal application entry, disposable data, no game or account sign-in.
# Uses only UI Automation and the owned launcher HWND: no global input.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Output,
    [ValidateSet('legacy','native')][string]$Backend
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'native-ui.ps1')
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class WardrobeCounters {
    [StructLayout(LayoutKind.Sequential)] public struct Ex2 {
        public uint Bytes,Faults;
        public ulong PeakWS,WS,PeakPaged,Paged,PeakNonPaged,NonPaged,PageFile,PeakCommit,Commit,PrivateWS,SharedCommit;
    }
    [DllImport("psapi.dll",SetLastError=true)] public static extern bool GetProcessMemoryInfo(IntPtr process,ref Ex2 value,uint bytes);
}
'@
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $Output) { throw 'Choose a new output directory.' }
$data = Join-Path $Output 'data'
[void](New-Item -ItemType Directory -Path $data,(Join-Path $Output 'appdata'))
'{"schema_version":1,"automatic_started_unix_ms":1}' | Set-Content -LiteralPath (Join-Path $data 'version-scan.json') -Encoding utf8NoBOM
$savedData = $env:APPDATA
$savedKey = $env:YLMCL_CURSEFORGE_API_KEY
$savedBackend = $env:YLMCL_WARDROBE_BACKEND
$app = $null
function Assert-TestForeground {
    $app.Refresh()
    if (!$app.MainWindowHandle -or [NativeUiQA]::GetForegroundWindow() -ne $app.MainWindowHandle) {
        throw 'The candidate no longer owns the foreground; reject this run.'
    }
}
function Record-Wardrobe([string]$Phase) {
    Assert-TestForeground
    $m = [WardrobeCounters+Ex2]::new()
    $m.Bytes = [Runtime.InteropServices.Marshal]::SizeOf($m)
    if (![WardrobeCounters]::GetProcessMemoryInfo($app.Handle,[ref]$m,$m.Bytes)) {
        throw [ComponentModel.Win32Exception]::new()
    }
    [ordered]@{
        phase=$Phase; backend=$env:YLMCL_WARDROBE_BACKEND; utc=[DateTime]::UtcNow.ToString('o')
        privateCommit=$m.Commit; peakCommit=$m.PeakCommit; privateWorkingSet=$m.PrivateWS
        modules=@($app.Modules | Where-Object ModuleName -Match 'RTSS|GPP64|Sogou|^d3d12|nvwgf|^d3d11' | Select-Object -ExpandProperty ModuleName)
    } | ConvertTo-Json -Compress | Add-Content -LiteralPath (Join-Path $Output 'counters.jsonl') -Encoding utf8NoBOM
}
try {
    $env:APPDATA = Join-Path $Output 'appdata'
    $env:YLMCL_CURSEFORGE_API_KEY = $null
    # PowerShell can export an omitted [string] as an empty variable. The
    # production default is selected by absence, not by an unknown override.
    if ($PSBoundParameters.ContainsKey('Backend')) {
        $env:YLMCL_WARDROBE_BACKEND = $Backend
    } else {
        $env:YLMCL_WARDROBE_BACKEND = $null
    }
    $app = Start-Pilot
    [void](Wait-Value {
        $app.Refresh()
        if ($app.HasExited) { throw "Launcher exited: $($app.ExitCode)" }
        $app.MainWindowHandle -and [NativeUiQA]::GetForegroundWindow() -eq $app.MainWindowHandle
    } "manual foreground focus ($Backend)" 45)
    [void](Control '打开玩家衣柜')
    Start-Sleep -Seconds 2
    Record-Wardrobe 'home'
    Invoke-Control '打开玩家衣柜'
    [void](Control '人物三维预览，视角 0°')
    for ($i=0;$i -lt 6;$i++) {
        Assert-TestForeground
        Invoke-Control '向右旋转'
        [void](Control ("人物三维预览，视角 $((45*($i+1))%360)°"))
    }
    Record-Wardrobe 'rotated'
    Assert-TestForeground
    $hwnd=$app.MainWindowHandle
    [void][NativeUiQA]::PostMessage($hwnd,0x100,[IntPtr]0x1b,[IntPtr]1)
    [void][NativeUiQA]::PostMessage($hwnd,0x101,[IntPtr]0x1b,[IntPtr]0xc0000001)
    [void](Control '打开玩家衣柜')
    Record-Wardrobe 'closed'
    Start-Sleep -Seconds 8
    Record-Wardrobe 'closed-settled'
    'complete' | Set-Content -LiteralPath (Join-Path $Output 'complete.txt') -Encoding utf8NoBOM
} finally {
    if ($app) { Close-Pilot }
    $env:APPDATA = $savedData
    $env:YLMCL_CURSEFORGE_API_KEY = $savedKey
    $env:YLMCL_WARDROBE_BACKEND = $savedBackend
}
