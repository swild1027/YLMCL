# Independent counter for the Windows world-point probe. Read only; no archive cleanup.
param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class YlmclAllocation {
    [StructLayout(LayoutKind.Sequential)]
    private struct StandardInfo {
        public long Allocated, EndOfFile;
        public uint Links;
        public byte DeletePending, Directory;
    }
    [DllImport("kernel32.dll", SetLastError=true)]
    private static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int kind, out StandardInfo info, uint size);
    public static long Bytes(string path) {
        using (var file = File.Open(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete)) {
            StandardInfo info;
            if (!GetFileInformationByHandleEx(file.SafeFileHandle, 1, out info, (uint)Marshal.SizeOf(typeof(StandardInfo))))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            return info.Allocated;
        }
    }
}
"@
$base = (Resolve-Path -LiteralPath $Directory).Path
$allocated = [long]0
$length = [long]0
foreach ($f in (Get-ChildItem -LiteralPath $base -File -Recurse -Force)) {
    if ($f.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Unexpected reparse point: $($f.FullName)" }
    $allocated += [YlmclAllocation]::Bytes($f.FullName)
    $length += $f.Length
}
[pscustomobject]@{fileBytes=$length;allocatedFileBytes=$allocated} | ConvertTo-Json -Compress
