param(
    [Parameter(Mandatory)][string]$Baseline,
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$Lab
)

$ErrorActionPreference = 'Stop'
$bins = @{
    before = (Resolve-Path -LiteralPath $Baseline).ProviderPath
    after = (Resolve-Path -LiteralPath $Candidate).ProviderPath
}
$archivePath = (Resolve-Path -LiteralPath $Archive).ProviderPath
$run = Join-Path (Resolve-Path -LiteralPath $Lab).ProviderPath ("pack-ab-" + [guid]::NewGuid().ToString('n').Substring(0, 10))
New-Item -Type Directory -Path $run | Out-Null

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class PackBenchmark {
    [StructLayout(LayoutKind.Sequential)] public struct Io {
        public ulong ReadCount, WriteCount, OtherCount, ReadBytes, WriteBytes, OtherBytes;
    }
    [StructLayout(LayoutKind.Sequential)] public struct Memory {
        public uint Size, Faults;
        public UIntPtr PeakWs, WorkingSet, QuotaPeakPaged, QuotaPaged, QuotaPeakNonPaged, QuotaNonPaged, Pagefile, PeakPagefile;
    }
    [StructLayout(LayoutKind.Sequential)] public struct Standard {
        public long Allocation, EndOfFile;
        public uint Links;
        public byte DeletePending, Directory;
    }
    [DllImport("kernel32.dll", SetLastError=true)] public static extern bool GetProcessIoCounters(SafeProcessHandle h, out Io counters);
    [DllImport("psapi.dll", SetLastError=true)] public static extern bool GetProcessMemoryInfo(SafeProcessHandle h, ref Memory counters, uint size);
    [DllImport("kernel32.dll", SetLastError=true)] public static extern bool GetProcessTimes(SafeProcessHandle h, out long created, out long exited, out long kernel, out long user);
    [DllImport("kernel32.dll", SetLastError=true)] public static extern bool GetFileInformationByHandleEx(SafeFileHandle h, int kind, out Standard info, int size);
    public static long Allocated(SafeFileHandle handle) {
        if (!GetFileInformationByHandleEx(handle, 1, out var info, Marshal.SizeOf<Standard>()))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        if (info.Links != 1)
            throw new InvalidOperationException("A result file is not an independent file");
        return info.Allocation;
    }
}
'@

$samples = foreach ($side in @('before', 'after', 'after', 'before')) {
    $data = Join-Path $run ($side + "-" + [guid]::NewGuid().ToString('n').Substring(0, 6))
    $start = [Diagnostics.ProcessStartInfo]::new($bins[$side])
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardError = $true
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    foreach ($arg in @('instance','import','--data-dir',$data,'--file',$archivePath,'--json')) {
        $start.ArgumentList.Add($arg)
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($start)
    try {
        $handle = $process.SafeHandle
        $output = $process.StandardOutput.ReadToEndAsync()
        $errorText = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $timer.Stop()
        if ($process.ExitCode -ne 0) { throw "$side import failed: $($errorText.Result)" }
        $counts = [PackBenchmark+Io]::new()
        $memory = [PackBenchmark+Memory]::new()
        $memory.Size = [Runtime.InteropServices.Marshal]::SizeOf($memory)
        [long]$created=0; [long]$exited=0; [long]$kernel=0; [long]$user=0
        if (![PackBenchmark]::GetProcessIoCounters($handle,[ref]$counts) -or
            ![PackBenchmark]::GetProcessMemoryInfo($handle,[ref]$memory,$memory.Size) -or
            ![PackBenchmark]::GetProcessTimes($handle,[ref]$created,[ref]$exited,[ref]$kernel,[ref]$user)) {
            throw 'Windows process counters did not remain readable.'
        }
        $receipt = $output.Result | ConvertFrom-Json
        $name = Split-Path -Leaf $data
        Set-Content -LiteralPath (Join-Path $run "$name.stdout.json") -Value $output.Result -Encoding utf8
        Set-Content -LiteralPath (Join-Path $run "$name.stderr.log") -Value $errorText.Result -Encoding utf8
        $measurement = [pscustomobject]@{
            side = $side; elapsed_ms = [math]::Round($timer.Elapsed.TotalMilliseconds, 1)
            cpu_ms = ($kernel + $user) / 10000.0
            peak_working_set = $memory.PeakWs.ToUInt64()
            process_read_bytes = $counts.ReadBytes
            process_write_bytes = $counts.WriteBytes
            game_root = $receipt.instance.game_dir
            provenance = ($errorText.Result -split "`n" | Where-Object { $_ -match 'pack provenance:' } | Select-Object -Last 1)
        }
        if ($side -eq 'after' -and !$measurement.provenance) {
            throw 'Candidate does not report materialized receipt work. Verify the executable.'
        }
        Write-Host ($measurement | ConvertTo-Json -Compress)
        $measurement
    } finally { $process.Dispose() }
}

function Measure-Tree([string]$directory) {
    $files = [Collections.Generic.SortedDictionary[string,string]]::new([StringComparer]::Ordinal)
    $logical = 0L
    $allocated = 0L
    foreach ($file in Get-ChildItem -LiteralPath $directory -Recurse -File -Force) {
        $relative = [IO.Path]::GetRelativePath($directory, $file.FullName)
        if ($relative -match '^\.ylmcl(\.|\\|$)|^\.ylmcl-runtime\.lock$') { continue }
        $files.Add($relative, (Get-FileHash -LiteralPath $file.FullName).Hash)
        $logical += $file.Length
        $open = [IO.File]::OpenHandle($file.FullName,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]'ReadWrite, Delete')
        try { $allocated += [PackBenchmark]::Allocated($open) } finally { $open.Dispose() }
    }
    [pscustomobject]@{ logical = $logical; allocated = $allocated; files = $files }
}

$before = Measure-Tree ($samples | Where-Object side -eq before | Select-Object -Last 1).game_root
$after = Measure-Tree ($samples | Where-Object side -eq after | Select-Object -Last 1).game_root
if ($before.files.Count -ne $after.files.Count) { throw 'Compared output file counts differ.' }
foreach ($entry in $before.files.GetEnumerator()) {
    if (!$after.files.ContainsKey($entry.Key) -or $after.files[$entry.Key] -ne $entry.Value) {
        throw "Compared output differs: $($entry.Key)"
    }
}
$result = [pscustomobject]@{
    archive = [IO.Path]::GetFileName($archivePath); samples = $samples
    equal_regular_files = $before.files.Count
    before_tree_bytes = $before.logical; after_tree_bytes = $after.logical
    before_allocated_bytes = $before.allocated; after_allocated_bytes = $after.allocated
}
$result | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $run 'result.json') -Encoding utf8
$result | ConvertTo-Json -Depth 8
