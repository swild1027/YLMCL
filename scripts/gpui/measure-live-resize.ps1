# Windows Release benchmark. It changes the size of its own foreground window,
# never the user's launcher. Use the same DPI and desktop for both executables.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Output,
    [ValidateRange(24, 400)][int]$Steps = 96,
    [switch]$Operator,
    # Layout managers and programmatic resizes do not enter the modal drag loop.
    [switch]$Unbracketed
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$Output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
if (Test-Path -LiteralPath $Output) { throw "Use a fresh output directory: $Output" }

$data = Join-Path $Output 'data'
$appdata = Join-Path $Output 'appdata'
[void](New-Item -ItemType Directory -Path $data, $appdata)
# Never make a timing run discover or register the user's installations.
'{"schema_version":1,"automatic_started_unix_ms":1}' |
    Set-Content -LiteralPath (Join-Path $data 'version-scan.json') -Encoding utf8NoBOM

Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
public static class LiveResizeMeasure {
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    struct Counters {
        public uint Size, Faults;
        public ulong PeakWorking, Working, PeakPaged, Paged, PeakNonPaged, NonPaged;
        public ulong PageFile, PeakPageFile, PrivateCommit, PrivateWorking, SharedCommit;
    }
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32")] static extern bool GetWindowRect(IntPtr window, out Rect bounds);
    [DllImport("user32")] static extern bool GetClientRect(IntPtr window, out Rect bounds);
    [DllImport("user32")] static extern bool IsIconic(IntPtr window);
    [DllImport("user32")] static extern bool SetWindowPos(IntPtr window, IntPtr after,
        int x, int y, int w, int h, uint flags);
    [DllImport("user32")] static extern IntPtr SendMessageTimeout(IntPtr window, uint message,
        IntPtr param, IntPtr data, uint flags, uint timeout, out IntPtr result);
    [DllImport("psapi", SetLastError=true)] static extern bool GetProcessMemoryInfo(
        IntPtr process, out Counters counters, uint bytes);

    public static void Run(IntPtr window, IntPtr process, int steps, string file, bool unbracketed) {
        var previous = SetThreadDpiAwarenessContext(new IntPtr(-4));
        try {
            if (!GetWindowRect(window, out var initial) || IsIconic(window))
                throw new InvalidOperationException("The probe needs a visible, non-minimized window.");
            int w = initial.Right - initial.Left, h = initial.Bottom - initial.Top;
            using var output = new StreamWriter(file, false);
            output.WriteLine("stage,step,tick,dpi,foreground,width,height,ms,privateWorkingBytes,privateCommitBytes,lifetimePeakCommitBytes");
            void Record(string stage, int step, double ms) {
                if (!GetClientRect(window, out var r) ||
                    !GetProcessMemoryInfo(process, out var m, (uint)Marshal.SizeOf<Counters>()))
                    throw new InvalidOperationException("Cannot sample the probe window.");
                output.WriteLine(FormattableString.Invariant(
                    $"{stage},{step},{Environment.TickCount64},{GetDpiForWindow(window)},{GetForegroundWindow()==window},{r.Right},{r.Bottom},{ms:F3},{m.PrivateWorking},{m.PrivateCommit},{m.PeakPageFile}"));
            }
            double RunMessage(uint message) {
                var t = Stopwatch.StartNew();
                if (SendMessageTimeout(window, message, IntPtr.Zero, IntPtr.Zero, 2, 5000, out _) == IntPtr.Zero)
                    throw new InvalidOperationException($"Resize message {message} timed out.");
                return t.Elapsed.TotalMilliseconds;
            }
            void Change(int step, int width, int height) {
                if (GetForegroundWindow() != window || IsIconic(window))
                    throw new InvalidOperationException("Probe lost foreground; rerun for a fair comparison.");
                var t = Stopwatch.StartNew();
                if (!SetWindowPos(window, IntPtr.Zero, 0, 0, width, height, 0x16))
                    throw new InvalidOperationException("SetWindowPos failed.");
                Record("resize", step, t.Elapsed.TotalMilliseconds);
            }
            Record("initial", -1, 0);
            if (!unbracketed) RunMessage(0x231); // WM_ENTERSIZEMOVE
            bool completedGesture = false;
            try {
                for (int i = 0; i < steps; ++i) {
                    double phase = 2 * Math.PI * i / 38.0;
                    Change(i, w + (int)Math.Round(310 * Math.Sin(phase) + i % 13),
                        h + (int)Math.Round(195 * Math.Sin(phase + 0.6) + i % 11));
                    Thread.Sleep(8);
                }
                Change(steps, w, h);
                completedGesture = true;
            } finally {
                if (unbracketed)
                    Record("finish", steps, 0);
                else if (completedGesture)
                    Record("finish", steps, RunMessage(0x232)); // WM_EXITSIZEMOVE
                else
                    SendMessageTimeout(window, 0x232, IntPtr.Zero, IntPtr.Zero, 2, 1000, out _);
            }
            var settling = Stopwatch.StartNew();
            while (settling.ElapsedMilliseconds < 5000) {
                Thread.Sleep(40);
                Record("settling", steps, 0);
            }
            Record("settled", steps, 0);
        } finally {
            if (previous != IntPtr.Zero) SetThreadDpiAwarenessContext(previous);
        }
    }
}
'@

$savedAppData = $env:APPDATA
$savedKey = $env:YLMCL_CURSEFORGE_API_KEY
$proc = $null
try {
    $env:APPDATA = $appdata
    Remove-Item Env:YLMCL_CURSEFORGE_API_KEY -ErrorAction SilentlyContinue
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.WorkingDirectory = Split-Path -Parent $Exe
    $start.UseShellExecute = $true
    if ($Operator) { $start.Arguments = '--server-console ' }
    $start.Arguments += '--data-dir "' + $data + '"'
    $proc = [Diagnostics.Process]::Start($start)
    $wait = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($proc.HasExited) { throw "Probe exited with $($proc.ExitCode)" }
        $proc.Refresh()
        $window = $proc.MainWindowHandle
        if ($window -ne 0) { break }
        Start-Sleep -Milliseconds 100
    } while ($wait.Elapsed.TotalSeconds -lt 15)
    if ($window -eq 0) { throw 'Probe window not found.' }
    if ([LiveResizeMeasure]::GetForegroundWindow() -ne $window) {
        [void][LiveResizeMeasure]::SetForegroundWindow($window)
    }
    Start-Sleep -Seconds 4
    [LiveResizeMeasure]::Run($window, $proc.Handle, $Steps, (Join-Path $Output 'resize.csv'), $Unbracketed.IsPresent)
} finally {
    if ($proc) {
        if (!$proc.HasExited -and $proc.CloseMainWindow()) { [void]$proc.WaitForExit(5000) }
        if (!$proc.HasExited) { $proc.Kill(); [void]$proc.WaitForExit(3000) }
        $proc.Dispose()
    }
    $env:APPDATA = $savedAppData
    $env:YLMCL_CURSEFORGE_API_KEY = $savedKey
}
