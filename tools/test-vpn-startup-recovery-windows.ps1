# Actual candidate executable, isolated encrypted profile, intentionally absent xray.
# No remote addresses, no real profile, no foreground keyboard/mouse actions.
param([Parameter(Mandatory=$true)][string]$Exe)
$ErrorActionPreference = 'Stop'
if ($env:OS -cne 'Windows_NT') { throw 'Windows native VPN recovery test requires Windows' }
. (Join-Path $PSScriptRoot 'fixture-windows-powershell.ps1')
Add-Type -AssemblyName System.Security.Cryptography.ProtectedData
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class VpnRecoveryDialog {
    private delegate bool EnumCallback(IntPtr h, IntPtr l);
    [DllImport("user32.dll", SetLastError=true)] private static extern bool EnumWindows(EnumCallback cb, IntPtr l);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h, StringBuilder b, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h, StringBuilder b, int n);
    [DllImport("user32.dll")] private static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", SetLastError=true, ExactSpelling=true)] [return: MarshalAs(UnmanagedType.Bool)] private static extern bool PostMessageW(IntPtr h, uint msg, UIntPtr w, IntPtr l);
    private static bool Match(IntPtr h, uint owner, string title) {
        uint p;
        if (GetWindowThreadProcessId(h, out p)==0 || p!=owner || !IsWindowVisible(h) || !IsWindowEnabled(h)) return false;
        var b=new StringBuilder(256);
        if (GetClassName(h,b,b.Capacity)==0 || b.ToString()!="#32770") return false;
        b.Clear();
        return GetWindowText(h,b,b.Capacity)>0 && b.ToString()==title;
    }
    public static long[] Find(uint owner, string title) {
        var matches=new List<long>();
        if (!EnumWindows((h,l)=>{if(Match(h,owner,title)) matches.Add(h.ToInt64());return true;},IntPtr.Zero))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return matches.ToArray();
    }
    public static void Cancel(long hwnd, uint owner, string title) {
        var h=new IntPtr(hwnd);
        if (!Match(h,owner,title)) throw new InvalidOperationException("Lost owned recovery dialog");
        var button=GetDlgItem(h,2); // IDCANCEL, locale independent
        uint p;
        if (button==IntPtr.Zero || GetWindowThreadProcessId(button,out p)==0 || p!=owner || !IsWindowVisible(button) || !IsWindowEnabled(button))
            throw new InvalidOperationException("Recovery Cancel control unavailable");
        var b=new StringBuilder(64);
        if (GetClassName(button,b,b.Capacity)==0 || !String.Equals(b.ToString(),"Button",StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Recovery Cancel is not a native button");
        // Invoke the standard dialog's exact button notification (WM_COMMAND,
        // IDCANCEL/BN_CLICKED), not a process kill or system-global input.
        if (!PostMessageW(h,0x111,new UIntPtr(2),button))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    }
}
'@
$source=(Resolve-Path -LiteralPath $Exe).Path
$temp=if ($env:RUNNER_TEMP) {$env:RUNNER_TEMP} else {[IO.Path]::GetTempPath()}
$parent=(Get-Item -LiteralPath $temp).FullName
$fixture=(New-Item -ItemType Directory (Join-Path $parent ('literust-vpn-recovery-'+[Guid]::NewGuid().ToString('N')))).FullName
$root=Join-Path $fixture 'LiteRustBrowser'
$bin=Join-Path $fixture 'bin'
$vault=Join-Path $root 'vpn.dpapi'
$profile=Join-Path $root 'browser-data.json'
$log=Join-Path $root 'diagnostics/startup.log'
$listener=$null
$accept=$null
$app=$null
try {
    New-Item -ItemType Directory $root,$bin | Out-Null
    $candidate=Join-Path $bin 'literust-browser.exe'
    Copy-Item -LiteralPath $source -Destination $candidate
    $loader=Join-Path (Split-Path -Parent $source) 'WebView2Loader.dll'
    if (-not (Test-Path -LiteralPath $loader -PathType Leaf)) { throw 'Candidate loader missing' }
    Copy-Item -LiteralPath $loader -Destination $bin
    if ((Get-ExactFixtureSha256 $source) -cne (Get-ExactFixtureSha256 $candidate) -or (Test-Path -LiteralPath (Join-Path $bin 'xray.exe'))) {
        throw 'Invalid isolated candidate payload'
    }
    $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
    $listener.Start()
    $accept=$listener.AcceptTcpClientAsync()
    $port=([Net.IPEndPoint]$listener.LocalEndpoint).Port
    $url="http://127.0.0.1:$port/forbidden-startup"
    # The synthetic key is locally valid but the engine is deliberately absent.
    $data=@{enabled=$true;system_scope=$false;selected=0;nodes=@(@{name='Fixture';outbound=@{
        protocol='http';settings=@{servers=@(@{address='127.0.0.1';port=$port})}
    }})}
    $scope=[Security.Cryptography.DataProtectionScope]::CurrentUser
    $json=[Text.Encoding]::UTF8.GetBytes(($data|ConvertTo-Json -Depth 10 -Compress))
    [IO.File]::WriteAllBytes($vault,[Security.Cryptography.ProtectedData]::Protect($json,$null,$scope))
    $vaultHash=Get-ExactFixtureSha256 $vault
    # A previously saved external tab and an explicit launch URL both target the
    # owned canary. Use current DPAPI envelope to avoid legacy migration writes.
    $state=@{tabs=@(@{id=1;url=$url;title='Fixture';back=@();forward=@()});active=0;browser_settings=@{startup='restore'}}
    $sealed=[Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes(($state|ConvertTo-Json -Depth 10 -Compress)),$null,$scope)
    [IO.File]::WriteAllBytes($profile,[byte[]]([Text.Encoding]::ASCII.GetBytes("LiteRustDPAPI1`0")+$sealed))
    $profileHash=Get-ExactFixtureSha256 $profile
    $spec=[Diagnostics.ProcessStartInfo]::new($candidate)
    $spec.UseShellExecute=$false
    $spec.WorkingDirectory=$bin
    $spec.EnvironmentVariables['LOCALAPPDATA']=$fixture
    foreach($arg in @('--profile','main','--open-url',$url)) {$spec.ArgumentList.Add($arg)}
    $app=[Diagnostics.Process]::Start($spec)
    [void]$app.Handle
    $title='LiteRust — восстановление VPN'
    $deadline=[DateTime]::UtcNow.AddSeconds(35)
    $dialogs=@()
    do {
        $app.Refresh()
        if ($app.HasExited) { throw 'Candidate exited before recovery modal' }
        if ($accept.IsCompleted) { throw 'Startup reached direct loopback canary' }
        $dialogs=@([VpnRecoveryDialog]::Find([uint32]$app.Id,$title))
        if ($dialogs.Count -gt 1) { throw 'Multiple owned recovery dialogs' }
        if ($dialogs.Count -eq 1) { break }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($dialogs.Count -ne 1) { throw 'No exact owned recovery dialog' }
    if ($app.MainModule.FileName -ine $candidate) { throw 'Unexpected dialog image' }
    Start-Sleep -Milliseconds 500
    if ($accept.IsCompleted) { throw 'Direct connection before recovery decision' }
    [VpnRecoveryDialog]::Cancel($dialogs[0],[uint32]$app.Id,$title)
    if (-not $app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'Cancel did not exit normally' }
    if ($accept.IsCompleted) { throw 'Direct connection after cancelling VPN recovery' }
    if ((Get-ExactFixtureSha256 $vault) -cne $vaultHash -or (Get-ExactFixtureSha256 $profile) -cne $profileHash) {
        throw 'Cancel changed the protected vault or saved session'
    }
    $trace=Get-Content -LiteralPath $log -Raw
    if ($trace -notmatch 'startup settings_loaded=' -or $trace -match 'startup (window_created|toolbar_created|interface_created|page_controller_ready|first_document_loaded)=') {
        throw 'Startup trace does not prove recovery before browser/WebView construction'
    }
    Write-Output 'PASS: actual candidate missing xray presented recovery modal; native Cancel exited 0; encrypted vault/session unchanged; no browser/WebView construction, direct canary hits=0'
} finally {
    if ($app -and -not $app.HasExited) { $app.Kill(); [void]$app.WaitForExit(5000) }
    if ($app) { $app.Dispose() }
    if ($accept -and $accept.Status -eq [Threading.Tasks.TaskStatus]::RanToCompletion) { $accept.Result.Dispose() }
    if ($listener) { $listener.Stop() }
    # Preserve real data; cleanup only the fresh synthetic fixture created here.
    $folder=Get-Item -LiteralPath $fixture
    if ($folder.Parent.FullName -ieq $parent -and $folder.Name -cmatch '^literust-vpn-recovery-[a-f0-9]{32}$' -and
        -not ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $fixture -Recurse -Force -ErrorAction SilentlyContinue
    }
}
