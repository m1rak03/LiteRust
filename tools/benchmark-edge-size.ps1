# Logical application payload bytes on an isolated Windows x64 runner, not
# occupied NTFS blocks, download size, or a prediction for a personal PC.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$LiteRustRoot,
    [Parameter(Mandatory)][string]$EdgeExe,
    [Parameter(Mandatory)][string]$OutputDir,
    [string]$InstallerPath,
    [string]$WebView2Exe
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Get-RealItem([string]$Path, [bool]$Directory) {
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction Stop
    if ($item.PSProvider.Name -ne 'FileSystem' -or $item.PSIsContainer -ne $Directory -or
        ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected ordinary filesystem item: $Path"
    }
    return $item
}

function Add-SizeItem($Rows, [string]$Component, [string]$Root, $Item) {
    # Never follow symbolic links, junctions or other reparse points outside
    # scope; abort rather than silently treating incomplete coverage as zero.
    if ($Item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Reparse point in measured scope for ${Component}: $($Item.FullName)"
    }
    if ($Item.PSIsContainer) {
        foreach ($child in (Get-ChildItem -LiteralPath $Item.FullName -Force -ErrorAction Stop)) {
            Add-SizeItem $Rows $Component $Root $child
        }
    } else {
        $relative = [IO.Path]::GetRelativePath($Root, $Item.FullName)
        $Rows.Add([pscustomobject]@{component=$Component; path=$relative; bytes=[long]$Item.Length})
    }
}

function Get-SizeSummary($Rows, [string]$Component) {
    [long]$total = 0; $count = 0
    foreach ($r in $Rows) {
        if ($r.component -eq $Component) { $total += $r.bytes; $count++ }
    }
    if ($count -le 0 -or $total -le 0) { throw "Empty payload for $Component" }
    return @{bytes=$total; fileCount=$count}
}

function Get-LiteRustSize($Rows, [string]$Directory) {
    $root = (Get-RealItem $Directory $true).FullName
    # Exact fresh install from packaging/setup.nsi; allow neither an incomplete
    # staged set nor a mixed application/profile tree.
    $expected = @('literust-browser.exe','WebView2Loader.dll','xray.exe','sing-box.exe',
        'libcronet.dll','SINGBOX-LICENSE.txt','SINGBOX-SOURCE.txt','SINGBOX-COPYING.txt',
        'system-vpn.ps1','XRAY-LICENSE.txt','XRAY-SOURCE.txt','literust.ico','Uninstall.exe')
    $files = @(Get-ChildItem -LiteralPath $root -Force -ErrorAction Stop)
    if ($files.Count -ne $expected.Count -or
        @($files | Where-Object { $_.PSIsContainer -or $_.Length -le 0 -or $_.Name -notin $expected }).Count) {
        throw "LiteRust is not the exact fresh 13-file NSIS payload at $root"
    }
    foreach ($file in $files) { Add-SizeItem $Rows LiteRust $root $file }
    $result = Get-SizeSummary $Rows LiteRust
    $result.root = $root
    $result.executable = Join-Path $root 'literust-browser.exe'
    $result.executableSHA256 = (Get-FileHash -LiteralPath $result.executable -Algorithm SHA256).Hash
    return $result
}

function Get-PeVersion([string]$Exe) {
    $v = (Get-RealItem $Exe $false).VersionInfo
    if ($v.FileMajorPart -le 0) { throw "Executable has no usable file version: $Exe" }
    return "$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart).$($v.FilePrivatePart)"
}

function Get-CurrentApplicationSize($Rows, [string]$Component, [string]$AppRoot, [string]$Version, [string]$Exe) {
    if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') { throw "Invalid measured version: $Version" }
    $root = (Get-RealItem $AppRoot $true).FullName
    $active = Get-RealItem (Join-Path $root $Version) $true
    $binary = Get-RealItem $Exe $false
    # Reject a launcher-only/stale version directory (or partially extracted tree).
    foreach ($name in @('msedge.dll','icudtl.dat')) {
        if ((Get-RealItem (Join-Path $active.FullName $name) $false).Length -le 0) { throw "Empty $Component payload: $name" }
    }
    if ($binary.DirectoryName -ne $root -and $binary.DirectoryName -ne $active.FullName) {
        throw "Executable outside measured active application: $Exe"
    }
    # Measure the root-level ordinary launchers/manifest and the entire
    # active version (resources, locales, support files, installer). Do not
    # walk other version directories or any sibling directory/profile.
    $outside = [Collections.Generic.List[string]]::new()
    foreach ($item in (Get-ChildItem -LiteralPath $root -Force -ErrorAction Stop)) {
        if ($item.PSIsContainer -and $item.FullName -ne $active.FullName) { $outside.Add($item.Name); continue }
        if (!$item.PSIsContainer -and $item.Name -match '^(old_|new_)') { $outside.Add($item.Name); continue }
        Add-SizeItem $Rows $Component $root $item
    }
    $result = Get-SizeSummary $Rows $Component
    $result.root=$root; $result.activeVersionRoot=$active.FullName; $result.version=$Version
    $result.executable=$binary.FullName
    $result.executableSHA256=(Get-FileHash -LiteralPath $binary.FullName -Algorithm SHA256).Hash
    $result.excludedRootEntries=@($outside.ToArray() | Sort-Object)
    return $result
}

function Get-LiteRustRegisteredVersion([string]$Root) {
    $versions = [Collections.Generic.List[string]]::new()
    foreach ($view in @([Microsoft.Win32.RegistryView]::Registry32,[Microsoft.Win32.RegistryView]::Registry64)) {
        $hive = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::CurrentUser,$view)
        $installed=$null; $uninstall=$null
        try {
            $installed=$hive.OpenSubKey('Software\LiteRust')
            $uninstall=$hive.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust')
            if (!$installed -or !$uninstall) { continue }
            $dir=[string]$installed.GetValue('InstallDir')
            if (!$dir -or [IO.Path]::GetFullPath($dir) -ne $Root) { continue }
            $version=[string]$uninstall.GetValue('DisplayVersion')
            if ($version) { $versions.Add($version) }
        } finally {
            if ($installed) { $installed.Dispose() }
            if ($uninstall) { $uninstall.Dispose() }
            $hive.Dispose()
        }
    }
    $unique=@($versions | Select-Object -Unique)
    if ($unique.Count -ne 1) { throw "No unique registered LiteRust version for $Root" }
    return $unique[0]
}

function Get-SelectedWebViewVersion([string]$Directory) {
    # Query the same WebView2 loader that ships beside LiteRust. Silently
    # choosing the newest name in a version directory can measure a
    # different (staged but inactive) runtime.
    if ($env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER -or $env:WEBVIEW2_RELEASE_CHANNEL_PREFERENCE -or
        $env:WEBVIEW2_CHANNEL_SEARCH_KIND -or $env:WEBVIEW2_RELEASE_CHANNELS) {
        throw 'Runtime selection override not supported on benchmark runner'
    }
    if (-not ('LiteRustSizeWebView' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LiteRustSizeWebView {
    [UnmanagedFunctionPointer(CallingConvention.StdCall, CharSet=CharSet.Unicode)]
    delegate int QueryVersion(string directory, out IntPtr value);
    public static string SelectedVersion(string path) {
        IntPtr module=NativeLibrary.Load(path);
        IntPtr value=IntPtr.Zero;
        try {
            var address=NativeLibrary.GetExport(module,"GetAvailableCoreWebView2BrowserVersionString");
            var query=Marshal.GetDelegateForFunctionPointer<QueryVersion>(address);
            Marshal.ThrowExceptionForHR(query(null,out value));
            return Marshal.PtrToStringUni(value);
        } finally {
            if (value!=IntPtr.Zero) Marshal.FreeCoTaskMem(value);
            NativeLibrary.Free(module);
        }
    }
}
'@
    }
    $v = [LiteRustSizeWebView]::SelectedVersion((Get-RealItem (Join-Path $Directory 'WebView2Loader.dll') $false).FullName)
    if ($v -notmatch '^\d+\.\d+\.\d+\.\d+$') { throw "Unsupported WebView2 selection: $v" }
    return $v
}

# Tests dot-source functions only; the public script requires real Windows
# installers, native metadata and runtime selection.
if ($MyInvocation.InvocationName -eq '.') { return }
if (!$IsWindows -or ![Environment]::Is64BitProcess) { throw 'Use x64 PowerShell 7 on an isolated Windows runner' }
$rows = [Collections.Generic.List[object]]::new()
$lite = Get-LiteRustSize $rows $LiteRustRoot
$lite.version = Get-LiteRustRegisteredVersion $lite.root
$edgeFile = Get-RealItem $EdgeExe $false
if ($edgeFile.Name -ne 'msedge.exe' -or $edgeFile.Directory.Name -ne 'Application') {
    throw 'Pass the active Edge Application/msedge.exe launcher'
}
$edgeVersion = Get-PeVersion $edgeFile.FullName
$edge = Get-CurrentApplicationSize $rows Edge $edgeFile.Directory.FullName $edgeVersion $edgeFile.FullName

$runtimeVersion = Get-SelectedWebViewVersion $lite.root
if (!$WebView2Exe) {
    $roots = @(${env:ProgramFiles(x86)},$env:ProgramFiles,$env:LOCALAPPDATA) | Where-Object { $_ } | Select-Object -Unique
    $matches = @(foreach ($base in $roots) {
        $path = Join-Path $base "Microsoft/EdgeWebView/Application/$runtimeVersion/msedgewebview2.exe"
        if (Test-Path -LiteralPath $path -PathType Leaf) { (Get-RealItem $path $false).FullName }
    })
    if ($matches.Count -ne 1) { throw "Cannot uniquely locate WebView2 executable for loader-selected $runtimeVersion" }
    $WebView2Exe = $matches[0]
}
$wvFile = Get-RealItem $WebView2Exe $false
if ($wvFile.Name -ne 'msedgewebview2.exe' -or $wvFile.Directory.Name -ne $runtimeVersion -or
    $wvFile.Directory.Parent.Name -ne 'Application' -or (Get-PeVersion $wvFile.FullName) -ne $runtimeVersion) {
    throw 'WebView2 executable or active file version does not match loader-selected version'
}
$webView = Get-CurrentApplicationSize $rows WebView2 $wvFile.Directory.Parent.FullName $runtimeVersion $wvFile.FullName
$os = Get-CimInstance -ClassName Win32_OperatingSystem -ErrorAction Stop
$summary = [ordered]@{
    schema=1; measuredAtUtc=[DateTime]::UtcNow.ToString('o')
    os=@{caption=$os.Caption; version=$os.Version; build=$os.BuildNumber; architecture=$os.OSArchitecture}
    metric='Sum of logical file lengths, counted once per included path, not physical space; hard links may share disk blocks.'
    scope='LiteRust: fresh installed NSIS directory including VPN payload and uninstaller. Edge/WebView2: root files (except staged/old launchers) plus the active version subtree. No separate updaters, other versions, caches or user profiles.'
    runtime='WebView2 is a shared prerequisite, reported separately; do not treat these rows as additive physical disk use.'
    liteRust=$lite; edge=$edge; webView2=$webView
}
if ($InstallerPath) {
    $installer = Get-RealItem $InstallerPath $false
    $summary.installer = @{path=$installer.Name;bytes=[long]$installer.Length;SHA256=(Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256).Hash; scope='compressed LiteRust download only; not comparable with installed app bytes'}
}
# Do not place measurement outputs in an application, publish file lists
# from working profiles, or replace earlier measurements in the same folder.
$out=[IO.Path]::GetFullPath($OutputDir)
foreach ($root in @($lite.root,$edge.root,$webView.root)) {
    $relative=[IO.Path]::GetRelativePath($root,$out)
    if ($relative -eq '.' -or (!$relative.StartsWith('..'+[IO.Path]::DirectorySeparatorChar) -and $relative -ne '..' -and ![IO.Path]::IsPathRooted($relative))) {
        throw 'Output directory must be outside measured applications'
    }
}
[void][IO.Directory]::CreateDirectory($out)
$summaryPath=Join-Path $out 'edge-size.json'
$listing=Join-Path $out 'edge-size-inventory.csv'
if ((Test-Path -LiteralPath $summaryPath) -or (Test-Path -LiteralPath $listing)) { throw 'Size measurement outputs already exist' }
$rows | Sort-Object component,path | Export-Csv -LiteralPath $listing -NoTypeInformation -Encoding utf8
$json=ConvertTo-Json -InputObject $summary -Depth 6
[IO.File]::WriteAllText($summaryPath,$json,[Text.UTF8Encoding]::new($false))
Write-Output $json
