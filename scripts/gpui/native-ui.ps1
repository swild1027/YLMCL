# Shared by real-window checks. $app, $Exe and the fresh $data directory
# are scoped by the caller. Only the test process's owned chooser is addressed.
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
Add-Type @"
using System;using System.Runtime.InteropServices;public class NativeUiQA {
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[StructLayout(LayoutKind.Sequential)] public struct Point { public int x,y; }
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
[DllImport("user32.dll")] public static extern bool ScreenToClient(IntPtr hwnd, ref Point point);
[DllImport("user32.dll")] public static extern IntPtr GetLastActivePopup(IntPtr owner);
[DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h,uint command);
[DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h,uint m,IntPtr w,string value);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
}
"@
$ui=[Windows.Automation.AutomationElement]
$scope=[Windows.Automation.TreeScope]::Descendants
function Wait-Value([scriptblock]$Read,[string]$Description,[int]$Timeout=12) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    do {
        try {$v=& $Read;if($v){return $v}}catch [System.Windows.Automation.ElementNotAvailableException] {}
        Start-Sleep -Milliseconds 75
    }while($timer.Elapsed.TotalSeconds -lt $Timeout)
    throw "Timed out: $Description"
}
function Start-Pilot([string[]]$Extra=@()) {
    $start=[Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Exe).ProviderPath)
    $start.UseShellExecute=$false
    $start.RedirectStandardError=$true
    foreach($argument in $Extra){$start.ArgumentList.Add($argument)}
    $start.ArgumentList.Add('--data-dir');$start.ArgumentList.Add($data)
    $process=[Diagnostics.Process]::Start($start)
    $script:pilotErrorRead=$process.StandardError.ReadToEndAsync()
    $process
}
function Control([string]$Name) {
    Wait-Value {
        $app.Refresh();if($app.HasExited){throw "Pilot exited: $($app.ExitCode)"}
        if($app.MainWindowHandle -eq 0){return}
        $el=$ui::FromHandle($app.MainWindowHandle).FindFirst($scope,([Windows.Automation.PropertyCondition]::new($ui::NameProperty,$Name)))
        if($el -and $el.Current.IsEnabled){$el}
    } $Name
}
function Invoke-Control([string]$Name) {(Control $Name).GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()}
function Toggle-Control([string]$Name) {(Control $Name).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()}
function Choose-Path([string]$Button,[string]$Path,[switch]$Folder) {
    Invoke-Control $Button
    Complete-OwnedChooser $Button $Path -Folder:$Folder
}
function Complete-OwnedChooser([string]$Button,[string]$Path,[switch]$Folder){
    $ok=Wait-Value {
        $hwnd=[NativeUiQA]::GetLastActivePopup($app.MainWindowHandle);if($hwnd -eq 0 -or $hwnd -eq $app.MainWindowHandle){return};$dlg=$ui::FromHandle($hwnd)
        if($dlg.Current.ProcessId -ne $app.Id -or $dlg.Current.ClassName -ne '#32770'){return}
        $owner=[NativeUiQA]::GetWindow($hwnd,4)
        if($owner -ne $app.MainWindowHandle){return}
        $find={param($id,$class) $dlg.FindFirst($scope,([Windows.Automation.AndCondition]::new(
            [Windows.Automation.PropertyCondition]::new($ui::AutomationIdProperty,$id),
            [Windows.Automation.PropertyCondition]::new($ui::ClassNameProperty,$class))))}
        $editId=if($Folder){'1152'}else{'1148'};$edit=& $find $editId 'Edit';$button=& $find '1' 'Button'
        if($edit.Current.NativeWindowHandle -and $button.Current.NativeWindowHandle){
            [void][NativeUiQA]::SendMessage([IntPtr]$edit.Current.NativeWindowHandle,12,[IntPtr]::Zero,(Resolve-Path -LiteralPath $Path).ProviderPath)
            [NativeUiQA]::PostMessage([IntPtr]$button.Current.NativeWindowHandle,245,[IntPtr]::Zero,[IntPtr]::Zero)
        }
    } "owned Windows file picker for $Button"
    if(!$ok){throw 'File selection failed'}
}
function Close-Pilot {
    if(!$app){return}
    if(!$app.HasExited){
        [void]$app.CloseMainWindow()
        if(!$app.WaitForExit(8000)){throw "Pilot did not close normally: $($app.Id)"}
    }
    $abnormal=$false
    if($script:pilotErrorRead){
        $err=$script:pilotErrorRead.GetAwaiter().GetResult();$script:pilotErrorRead=$null
        $log=Join-Path (Split-Path -Parent $data) ("native-"+$app.Id+"-stderr.log")
        $err|Set-Content -LiteralPath $log
        $abnormal=$err -match 'panicked at |panic in a function that cannot unwind'
    }
    if($app.ExitCode -ne 0 -or $abnormal){throw "Native window exit=$($app.ExitCode), panic=$abnormal; see $log"}
}

function Send-TestKeys([string]$Keys) {
    if([NativeUiQA]::GetForegroundWindow() -ne $app.MainWindowHandle){throw 'Test window lost foreground'}
    (New-Object -ComObject WScript.Shell).SendKeys($Keys)
}
function Focus-TestControl([string]$Name){
    $control=Control $Name;$shell=New-Object -ComObject WScript.Shell
    if(!$shell.AppActivate($app.Id)){throw 'Cannot activate test window'};$control.SetFocus()
}
function Select-TestChoice([string]$Label,[string]$Search,[string]$Query,[switch]$Escape) {
    Focus-TestControl $Label;Send-TestKeys '{ENTER}';[void](Control $Search)
    # Insert the filter through the native text provider. ASCII letters sent as
    # virtual keys can legitimately remain in composition under a Chinese IME.
    # Enter/Escape below test the actual keyboard commit/cancel separately.
    $edit=Control $Search
    $edit.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($Query)
    [void](Wait-Value {if($edit.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value -ceq $Query){$true}} "typed filter: $Label = $Query")
    # Wait for the actual filtered option, rather than racing IME or layout.
    $option=Wait-Value {
        $ui::FromHandle($app.MainWindowHandle).FindAll($scope,([Windows.Automation.PropertyCondition]::new($ui::ControlTypeProperty,[Windows.Automation.ControlType]::ListItem)))|
            Where-Object {$_.Current.Name -like "*$Query*"}|Select-Object -First 1
    } "matching option: $Query"
    if($Escape){Send-TestKeys '{ESC}'}else{Send-TestKeys '{ENTER}'}
    [void](Wait-Value {if($ui::FocusedElement.Current.Name -eq $Label){$true}} "focus returned: $Label ($Query, Escape=$Escape)")
}

# Inject a real down/up sequence through our test window's message queue, not
# UIA Invoke: the two activate on different edges of a mouse gesture.
function Click-TestPointAt([string]$Name) {
    $previous=[NativeUiQA]::SetThreadDpiAwarenessContext([IntPtr](-4))
    try {
        $el=Control $Name;$bounds=$el.Current.BoundingRectangle
        if($el.Current.ProcessId -ne $app.Id -or $bounds.IsEmpty -or $el.Current.IsOffscreen){throw "No visible test control: $Name"}
        $point=[NativeUiQA+Point]::new()
        $point.x=[int]($bounds.X+$bounds.Width/2);$point.y=[int]($bounds.Y+$bounds.Height/2)
        if(![NativeUiQA]::ScreenToClient($app.MainWindowHandle,[ref]$point)){throw "Cannot locate $Name in its own window"}
        $where=[IntPtr](($point.y -shl 16) -bor ($point.x -band 65535))
        foreach($msg in 512,513,514){
            $button=if($msg -eq 513){1}else{0}
            if(![NativeUiQA]::PostMessage($app.MainWindowHandle,$msg,$button,$where)){throw "Pointer event failed for $Name"}
            Start-Sleep -Milliseconds 50
        }
    } finally { if($previous -ne [IntPtr]::Zero){[void][NativeUiQA]::SetThreadDpiAwarenessContext($previous)} }
}
