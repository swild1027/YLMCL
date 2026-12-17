# Compositor-level measurement: no screenshots, user profile, or global input
# hooks. Only the isolated test window's portrait pixels are read. Motion stops
# if the foreground window or pointer is taken over.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$Data,
      [Parameter(Mandatory)][ValidateSet('Native','Web')]$Lane,
      [Parameter(Mandatory)][string]$OutputDir,[Parameter(Mandatory)][string]$RunName,[switch]$PhysicalPointer,[switch]$FastCircle)
$ErrorActionPreference='Stop'
if($FastCircle -and ($PhysicalPointer -or $Lane -ne 'Native')){throw 'FastCircle requires the native replay build and simulated input.'}
if($RunName -notmatch '^[a-zA-Z0-9_-]+$'){throw 'Choose a simple run name'}
$folder=(New-Item -Force -ItemType Directory -Path $OutputDir).FullName
$csv=Join-Path $folder "$RunName.csv";if(Test-Path $csv){throw 'Choose a new output name'}
$tool=Join-Path $folder 'portrait-motion.exe'
$source=(Resolve-Path (Join-Path $PSScriptRoot portrait-motion.cpp)).ProviderPath
if(!(Test-Path $tool) -or (Get-Item $tool).LastWriteTimeUtc -lt (Get-Item $source).LastWriteTimeUtc){
    $vs=& "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    Import-Module (Join-Path $vs 'Common7/Tools/Microsoft.VisualStudio.DevShell.dll')
    Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments '-arch=x64 -host_arch=x64'|Out-Null
    Push-Location $folder
    try { & cl /nologo /std:c++20 /O2 /EHsc /utf-8 $source "/Fe:$tool" /link d3d11.lib dxgi.lib user32.lib winmm.lib
       if($LASTEXITCODE){throw 'DXGI motion probe did not compile'}
    }finally{Pop-Location}
}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms
Add-Type 'using System;using System.Runtime.InteropServices;public class MotionLayout{[DllImport("user32.dll")]public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);[DllImport("user32.dll")]public static extern IntPtr GetForegroundWindow();[DllImport("user32.dll")]public static extern uint GetDpiForWindow(IntPtr h);[DllImport("user32.dll")]public static extern bool SetWindowPos(IntPtr h,IntPtr a,int x,int y,int w,int height,uint flags);}'
[void][MotionLayout]::SetThreadDpiAwarenessContext([IntPtr](-4))
$dir=(Resolve-Path -LiteralPath $Data).ProviderPath
$args0=if($Lane -eq 'Native'){@('--data-dir',$dir)}else{@("--data-dir=$dir","--webview-data-dir=$folder/web-profile")}
$start=[Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Exe).ProviderPath);$start.UseShellExecute=$false;$start.RedirectStandardError=$true;foreach($arg in $args0){$start.ArgumentList.Add($arg)}
if($FastCircle){$start.EnvironmentVariables['YLMCL_PORTRAIT_MESSAGE_PROBE']='1'}
if($PhysicalPointer){
    Add-Type 'using System;using System.Runtime.InteropServices;public class MotionQuiet{[StructLayout(LayoutKind.Sequential)]struct Info{public uint size,tick;}[DllImport("user32.dll")]static extern bool GetLastInputInfo(ref Info i);public static bool Idle(){var i=new Info();i.size=(uint)Marshal.SizeOf(i);return GetLastInputInfo(ref i)&&unchecked((uint)Environment.TickCount-i.tick)>30000;}}'
    if(![MotionQuiet]::Idle()){throw 'Physical pointer is in use; test did not start'}
}
$app=[Diagnostics.Process]::Start($start);$stderr=$app.StandardError.ReadToEndAsync()
try{
    $end=(Get-Date).AddSeconds(20)
    do{$app.Refresh();$hwnd=$app.MainWindowHandle;if($hwnd -eq 0){Start-Sleep -Milliseconds 50}}while($hwnd -eq 0 -and (Get-Date) -lt $end)
    if($hwnd -eq 0){throw 'No test window'}
    $scale=[MotionLayout]::GetDpiForWindow($hwnd)/96;$screen=[Windows.Forms.Screen]::FromHandle($hwnd).WorkingArea
    $width=[Math]::Min([int](1200*$scale),$screen.Width-90);$height=[Math]::Min([int](780*$scale),$screen.Height-20)
    if(![MotionLayout]::SetWindowPos($hwnd,[IntPtr]::Zero,$screen.Left+45,$screen.Top+10,$width,$height,4)){throw 'Cannot position test window'}
    $shell=New-Object -ComObject WScript.Shell
    $ui=[Windows.Automation.AutomationElement];$scope=[Windows.Automation.TreeScope]::Descendants
    $cond=[Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::Button)
    do {
       $button=$ui::FromHandle($hwnd).FindAll($scope,$cond)|Where-Object {$_.Current.Name -eq '打开玩家衣柜' -or $_.Current.Name -like '预览玩家*的皮肤'}|Select-Object -First 1
       if(!$button){Start-Sleep -Milliseconds 80}
    }while(!$button -and (Get-Date) -lt $end)
    if(!$button){throw 'No actual equipped portrait button'}
    Start-Sleep -Milliseconds 1700
    $app.Refresh();if($app.HasExited){throw "Test application exited before the run: $($app.ExitCode)"}
    $hwnd=$app.MainWindowHandle
    $button=$ui::FromHandle($hwnd).FindAll($scope,$cond)|Where-Object {$_.Current.Name -eq '打开玩家衣柜' -or $_.Current.Name -like '预览玩家*的皮肤'}|Select-Object -First 1
    if(!$button){throw 'The equipped portrait is no longer present'}
    $b=$button.Current.BoundingRectangle
    if($b.IsEmpty){throw 'The equipped portrait has no layout bounds'}
    if([MotionLayout]::GetForegroundWindow() -ne $hwnd){
        [void]$shell.AppActivate($app.Id)
        $action=$ui::FromHandle($hwnd).FindFirst($scope,([Windows.Automation.PropertyCondition]::new($ui::NameProperty,'启动游戏')))
        if($FastCircle){$action=$button}
        if($action -and $action.Current.IsEnabled){$action.SetFocus()}
        Start-Sleep -Milliseconds 160
    }
    if([MotionLayout]::GetForegroundWindow() -ne $hwnd){throw 'No foreground test window; stopping without further focus requests'}
     $mode=if($FastCircle){"circle"}elseif($PhysicalPointer){"physical"}else{"messages"}
    & $tool ($hwnd.ToInt64()) ([int]$b.Left) ([int]$b.Top) ([int]$b.Width) ([int]$b.Height) $csv $mode |Tee-Object "$folder/$RunName.log"
    if($LASTEXITCODE){throw 'Motion measurement interrupted or unavailable'}
}finally{if(!$app.HasExited){[void]$app.CloseMainWindow();if(!$app.WaitForExit(8000)){throw "QA window did not close: $($app.Id)"}};if($app.HasExited){$stderr.GetAwaiter().GetResult()|Set-Content "$folder/$RunName-app.log"}}
