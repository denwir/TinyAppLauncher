$ErrorActionPreference = 'Stop'

function Assert-MediumIntegrity([string] $Path) {
    if (-not ('TinyAppLauncher.FileIntegrity' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Principal;

namespace TinyAppLauncher {
    public static class FileIntegrity {
        [DllImport("advapi32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetNamedSecurityInfo(
            string path, int objectType, int information, IntPtr owner, IntPtr group,
            IntPtr dacl, out IntPtr sacl, out IntPtr descriptor);

        [DllImport("advapi32.dll", SetLastError = true)]
        private static extern bool GetAce(IntPtr acl, int index, out IntPtr ace);

        [DllImport("kernel32.dll")]
        private static extern IntPtr LocalFree(IntPtr pointer);

        public static void AssertMedium(string path) {
            const int FileObject = 1;
            const int LabelSecurityInformation = 0x10;
            const int MandatoryLabelAce = 0x11;
            IntPtr sacl, descriptor;
            int status = GetNamedSecurityInfo(path, FileObject, LabelSecurityInformation,
                IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, out sacl, out descriptor);
            if (status != 0) throw new Win32Exception(status);
            try {
                // An absent mandatory label defaults to Medium.
                if (sacl == IntPtr.Zero) return;
                int aceCount = (ushort)Marshal.ReadInt16(sacl, 4);
                for (int i = 0; i < aceCount; i++) {
                    IntPtr ace;
                    if (!GetAce(sacl, i, out ace))
                        throw new Win32Exception(Marshal.GetLastWin32Error());
                    if (Marshal.ReadByte(ace) != MandatoryLabelAce) continue;
                    string sid = new SecurityIdentifier(IntPtr.Add(ace, 8)).Value;
                    if (sid != "S-1-16-8192")
                        throw new InvalidOperationException("Expected Medium integrity: " + sid);
                }
            } finally {
                LocalFree(descriptor);
            }
        }
    }
}
'@
    }
    [TinyAppLauncher.FileIntegrity]::AssertMedium($Path)
}

$tokenGroups = & whoami.exe /groups /fo csv /nh
if ($LASTEXITCODE -ne 0 -or -not ($tokenGroups -match '"S-1-16-8192"')) {
    throw 'Run this script from a regular Medium integrity PowerShell session.'
}

$project = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $project
try {
    Get-Command rc.exe -ErrorAction Stop | Out-Null
    & cargo build --locked --release --target-dir target
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo build failed with exit code $LASTEXITCODE."
    }

    $source = Join-Path $project 'target/release/AppLauncher.exe'
    $builds = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'TinyAppLauncher-Builds'
    $build = Join-Path $builds ([Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($build)
    $exe = Join-Path $build 'AppLauncher.exe'
    # Create a new file under the normal user token, without copying security metadata.
    $file = [IO.File]::Open($exe, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        $bytes = [IO.File]::ReadAllBytes($source)
        $file.Write($bytes, 0, $bytes.Length)
    } finally {
        $file.Dispose()
    }
    if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
        throw 'Published executable does not match the Cargo output.'
    }
    Assert-MediumIntegrity $exe
    & icacls.exe $exe
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not inspect the published executable.'
    }
    Write-Output $exe
} finally {
    Pop-Location
}
