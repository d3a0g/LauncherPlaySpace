[CmdletBinding(SupportsShouldProcess)]
param([switch]$Apply)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'This script uses Windows file allocation metadata.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$prefix = $root + [IO.Path]::DirectorySeparatorChar

function Get-SafeItem([string]$Path) {
    $fullPath = [IO.Path]::GetFullPath($Path)
    if (-not $fullPath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Path is outside the project: $fullPath"
    }
    $item = Get-Item -LiteralPath $fullPath -Force
    $cursor = $item
    while ($null -ne $cursor) {
        if ($cursor.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            throw "Linked path: $($cursor.FullName)"
        }
        if ($cursor.FullName -eq $root) { break }
        $cursor = if ($cursor -is [IO.DirectoryInfo]) { $cursor.Parent } else { $cursor.Directory }
    }
    return $item
}

$branchRoot = & git -C $root rev-parse --show-toplevel
if ($LASTEXITCODE -ne 0 -or [IO.Path]::GetFullPath($branchRoot) -ne $root) {
    throw 'The script must be in the scripts folder of the PlaySpace Git checkout.'
}
foreach ($manifest in @('PlaySpaceNext/package.json', 'PlaySpaceNext/package-lock.json',
        'PlaySpaceNext/src-tauri/Cargo.toml', 'PlaySpaceNext/src-tauri/Cargo.lock')) {
    if ((Get-SafeItem (Join-Path $root $manifest)).PSIsContainer) { throw "Missing file: $manifest" }
}

if (-not ('PlaySpaceArtifactStorage' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public static class PlaySpaceArtifactStorage {
    [StructLayout(LayoutKind.Sequential)]
    struct Identity {
        public uint Attributes;
        public System.Runtime.InteropServices.ComTypes.FILETIME Creation, Access, Write;
        public uint Volume, HighSize, LowSize, Links, HighId, LowId;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Standard {
        public long AllocationSize, EndOfFile;
        public uint Links;
        public byte DeletePending, Directory;
    }

    public sealed class FileAllocation {
        public long Bytes;
        public int Links;
        public string Key;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern SafeFileHandle CreateFileW(string path, uint access, uint share,
        IntPtr security, uint disposition, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle file, out Identity info);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetFileInformationByHandleEx(SafeFileHandle file, int kind,
        out Standard info, uint size);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern uint GetCompressedFileSizeW(string path, out uint high);

    public static FileAllocation Read(string path) {
        string native = @"\\?\" + path;
        using (var file = CreateFileW(native, 0x80, 7, IntPtr.Zero, 3, 0x00200000, IntPtr.Zero)) {
            Identity identity;
            Standard standard;
            if (file.IsInvalid || !GetFileInformationByHandle(file, out identity) ||
                !GetFileInformationByHandleEx(file, 1, out standard, (uint)Marshal.SizeOf(typeof(Standard))))
                throw new Win32Exception(Marshal.GetLastWin32Error());
            if ((identity.Attributes & 0x400) != 0 || standard.Directory != 0)
                throw new InvalidOperationException("The selected file is linked or changed.");
            long bytes = standard.AllocationSize;
            if ((identity.Attributes & 0xA00) != 0) {
                uint high;
                uint low = GetCompressedFileSizeW(native, out high);
                if (low == UInt32.MaxValue && Marshal.GetLastWin32Error() != 0)
                    throw new Win32Exception(Marshal.GetLastWin32Error());
                bytes = ((long)high << 32) + low;
            }
            return new FileAllocation {
                Bytes = bytes,
                Links = (int)standard.Links,
                Key = identity.Volume.ToString("x8") + ":" + identity.HighId.ToString("x8") + identity.LowId.ToString("x8")
            };
        }
    }
}
"@
}

$targets = @(
    @{ Path = 'PlaySpaceNext/src-tauri/target/debug'; Marker = 'PlaySpaceNext/src-tauri/target/CACHEDIR.TAG'; Text = '^Signature: 8a477f597d28d172789f06886806bc55$' },
    @{ Path = 'PlaySpaceNext/src-tauri/target/release'; Marker = 'PlaySpaceNext/src-tauri/target/CACHEDIR.TAG'; Text = '^Signature: 8a477f597d28d172789f06886806bc55$' },
    @{ Path = 'PlaySpaceNext/src-tauri/target/incremental'; Marker = 'PlaySpaceNext/src-tauri/target/CACHEDIR.TAG'; Text = '^Signature: 8a477f597d28d172789f06886806bc55$' },
    @{ Path = 'PlaySpaceNext/node_modules'; Marker = 'PlaySpaceNext/node_modules/.package-lock.json'; Text = '"lockfileVersion"\s*:' },
    @{ Path = 'PlaySpaceNext/dist'; Marker = 'PlaySpaceNext/dist/index.html'; Text = 'src="/assets/[^"]+\.js"' },
    @{ Path = 'PlaySpaceNext/tsconfig.tsbuildinfo'; Marker = 'PlaySpaceNext/tsconfig.tsbuildinfo'; Text = '"version"\s*:\s*"\d+\.\d+\.\d+"' }
)

function Measure-GeneratedArtifact($Target) {
    $relative = $Target.Path
    $absolute = Join-Path $root $relative
    $item = Get-SafeItem $absolute
    $tracked = @(& git -C $root ls-files -- $relative)
    if ($LASTEXITCODE -ne 0 -or $tracked.Count -gt 0) { throw 'Git lists tracked files in the selected path.' }
    & git -C $root check-ignore -q -- $relative
    if ($LASTEXITCODE -ne 0) { throw 'The generated path must be ignored by Git.' }
    $marker = Get-SafeItem (Join-Path $root $Target.Marker)
    if ($marker.PSIsContainer -or -not (Select-String -LiteralPath $marker.FullName -Pattern $Target.Text -Quiet)) {
        throw 'The marker for generated content is missing or invalid.'
    }

    $pending = [Collections.Generic.Stack[IO.FileSystemInfo]]::new()
    $pending.Push($item)
    $allocated = [long]0
    $fileCount = [long]0
    $shared = @{}
    while ($pending.Count -gt 0) {
        $entry = $pending.Pop()
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Linked path: $($entry.FullName)" }
        if ($entry.Name -match '^(\.git|\.secrets|\.local-data|\.env(\..+)?|GameLauncherPRO|io\.playspace\.next\.local|preferences\.json|games\.json|id_(rsa|ed25519)|latest(-v2)?\.json|SHA256SUMS\.txt)$' -or
            $entry.Name -match '(\.(dpapi|pfx|p12|key|pem|sig)|-Setup\.exe)$') {
            throw "Protected data in generated tree: $($entry.FullName)"
        }
        if ($entry -is [IO.DirectoryInfo]) {
            foreach ($child in $entry.EnumerateFileSystemInfos()) { $pending.Push($child) }
            continue
        }
        $file = [PlaySpaceArtifactStorage]::Read($entry.FullName)
        $fileCount++
        if ($file.Links -le 1) {
            $allocated += $file.Bytes
        } else {
            if (-not $shared.ContainsKey($file.Key)) { $shared[$file.Key] = @{ Count = 0; Links = $file.Links; Bytes = $file.Bytes } }
            $shared[$file.Key].Count++
        }
    }
    foreach ($record in $shared.Values) {
        if ($record.Count -eq $record.Links) { $allocated += $record.Bytes }
    }
    [pscustomobject]@{ Path = $relative; Absolute = $item.FullName; Directory = $item.PSIsContainer; Files = $fileCount; EstimatedBytes = $allocated }
}

$drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($root))
$freeBefore = $drive.TotalFreeSpace
$selected = @(
    foreach ($target in $targets) {
        if (-not (Test-Path -LiteralPath (Join-Path $root $target.Path))) { continue }
        try { Measure-GeneratedArtifact $target }
        catch { Write-Warning "Skipped $($target.Path). $($_.Exception.Message)" }
    }
)
$selected | Format-Table Path, Files, EstimatedBytes -AutoSize | Out-Host
$estimate = [long]0
foreach ($candidate in $selected) { $estimate += $candidate.EstimatedBytes }
Write-Output ("Estimated reclaimable bytes: {0}" -f [long]$estimate)
if (-not $Apply) { return }

foreach ($candidate in $selected) {
    if ($PSCmdlet.ShouldProcess($candidate.Absolute, 'Remove generated build artifact')) {
        $rule = $targets | Where-Object Path -EQ $candidate.Path
        $verified = Measure-GeneratedArtifact $rule
        if ($verified.Files -ne $candidate.Files -or $verified.EstimatedBytes -ne $candidate.EstimatedBytes) {
            Write-Warning "Skipped changed directory $($verified.Path)."
            continue
        }
        if ($verified.Directory) {
            Remove-Item -LiteralPath $verified.Absolute -Recurse -Force
        } else {
            Remove-Item -LiteralPath $verified.Absolute -Force
        }
        if (Test-Path -LiteralPath $verified.Absolute) { throw "Deletion incomplete: $($verified.Path)" }
        Write-Output ("Removed {0} entries in {1}" -f $verified.Files, $verified.Path)
    }
}
Write-Output ("Measured change in volume free bytes: {0}" -f ($drive.TotalFreeSpace - $freeBefore))
