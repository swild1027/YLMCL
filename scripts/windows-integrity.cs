// Read-only Windows integrity diagnostics for local build/acceptance tooling.
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Ylmcl.DevTools {
    public static class WindowsIntegrity {
        [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
        static extern uint GetNamedSecurityInfoW(string name, int type, uint info,
            IntPtr owner, IntPtr group, IntPtr dacl, IntPtr sacl, out IntPtr descriptor);
        [DllImport("advapi32.dll", SetLastError = true)]
        static extern bool GetSecurityDescriptorSacl(IntPtr sd, out bool present, out IntPtr sacl, out bool defaulted);
        [DllImport("advapi32.dll", SetLastError = true)]
        static extern bool GetAce(IntPtr acl, uint index, out IntPtr ace);
        [DllImport("advapi32.dll")]
        static extern IntPtr GetSidSubAuthorityCount(IntPtr sid);
        [DllImport("advapi32.dll")]
        static extern IntPtr GetSidSubAuthority(IntPtr sid, uint index);
        [DllImport("advapi32.dll", SetLastError = true)]
        static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("advapi32.dll", SetLastError = true)]
        static extern bool GetTokenInformation(IntPtr token, int kind, IntPtr buffer, int size, out int returned);
        [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
        [DllImport("kernel32.dll")] static extern IntPtr LocalFree(IntPtr memory);

        static int SidRid(IntPtr sid) {
            byte count = Marshal.ReadByte(GetSidSubAuthorityCount(sid));
            if (count == 0) throw new InvalidOperationException("Invalid integrity SID");
            return Marshal.ReadInt32(GetSidSubAuthority(sid, (uint)(count - 1)));
        }

        // Null means no explicit mandatory label; it does not mean Low.
        public static int? FileRid(string path) {
            IntPtr sd;
            uint error = GetNamedSecurityInfoW(path, 1, 0x10, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, out sd);
            if (error != 0) throw new Win32Exception((int)error);
            try {
                bool present, defaulted;
                IntPtr acl;
                if (!GetSecurityDescriptorSacl(sd, out present, out acl, out defaulted))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                if (!present || acl == IntPtr.Zero) return null;
                int count = (ushort)Marshal.ReadInt16(acl, 4);
                for (uint i = 0; i < count; i++) {
                    IntPtr ace;
                    if (!GetAce(acl, i, out ace)) throw new Win32Exception(Marshal.GetLastWin32Error());
                    if (Marshal.ReadByte(ace) == 0x11) return SidRid(IntPtr.Add(ace, 8));
                }
                return null;
            } finally { LocalFree(sd); }
        }

        public static int ProcessRid() {
            return ProcessRid(GetCurrentProcess());
        }

        public static int ProcessRid(IntPtr process) {
            IntPtr token;
            if (!OpenProcessToken(process, 8, out token))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            IntPtr buffer = Marshal.AllocHGlobal(1024);
            try {
                int returned;
                if (!GetTokenInformation(token, 25, buffer, 1024, out returned))
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                return SidRid(Marshal.ReadIntPtr(buffer));
            } finally { Marshal.FreeHGlobal(buffer); CloseHandle(token); }
        }
    }
}
