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
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumCallback cb, IntPtr l);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)] private static extern IntPtr SendMessageTimeoutW(IntPtr h, uint msg, UIntPtr w, [Out] StringBuilder text, uint flags, uint timeout, out UIntPtr result);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h, StringBuilder b, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h, StringBuilder b, int n);
    [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr h);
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
    public static bool HasPrompt(long hwnd, uint owner, string title, string snippet) {
        var h=new IntPtr(hwnd);
        if (!Match(h,owner,title)) return false;
        bool found=false;
        EnumChildWindows(h,(child,l)=>{
            uint p;
            var cls=new StringBuilder(64);
            if (GetWindowThreadProcessId(child,out p)==0 || p!=owner || !IsWindowVisible(child) ||
                GetClassName(child,cls,cls.Capacity)==0 || !String.Equals(cls.ToString(),"Static",StringComparison.OrdinalIgnoreCase)) return true;
            var text=new StringBuilder(1024);
            UIntPtr read;
            // WM_GETTEXT is marshalled for this standard control across processes.
            if (SendMessageTimeoutW(child,0xD,new UIntPtr((uint)text.Capacity),text,3,300,out read)!=IntPtr.Zero &&
                text.ToString().Contains(snippet)) { found=true; return false; }
            return true;
        },IntPtr.Zero);
        return found;
    }
    private static List<IntPtr> VisibleButtons(IntPtr h, uint owner, int id) {
        var matches=new List<IntPtr>();
        EnumChildWindows(h,(child,l)=>{
            uint p;
            var cls=new StringBuilder(64);
            if (GetWindowThreadProcessId(child,out p)!=0 && p==owner &&
                (id==-1 || GetDlgCtrlID(child)==id) && IsWindowVisible(child) && IsWindowEnabled(child) &&
                GetClassName(child,cls,cls.Capacity)!=0 &&
                String.Equals(cls.ToString(),"Button",StringComparison.OrdinalIgnoreCase))
                matches.Add(child);
            return true;
        },IntPtr.Zero);
        return matches;
    }
    public static string ButtonState(long hwnd, uint owner, string title, string snippet) {
        if (!HasPrompt(hwnd,owner,title,snippet)) return "expected prompt absent";
        var states=new List<string>();
        EnumChildWindows(new IntPtr(hwnd),(child,l)=>{
            uint p;
            var cls=new StringBuilder(64);
            if (GetWindowThreadProcessId(child,out p)!=0 && p==owner &&
                GetClassName(child,cls,cls.Capacity)!=0 &&
                String.Equals(cls.ToString(),"Button",StringComparison.OrdinalIgnoreCase))
                states.Add(String.Format("{0}:visible={1},enabled={2}",GetDlgCtrlID(child),
                    IsWindowVisible(child),IsWindowEnabled(child)));
            return true;
        },IntPtr.Zero);
        return String.Join(";",states);
    }
    // Never post to an unavailable control. MessageBox may expose its text
    // before the exact control is visible and enabled; wait for both.
    public static bool TryClick(long hwnd, uint owner, string title, string snippet, int id) {
        var h=new IntPtr(hwnd);
        if (!HasPrompt(hwnd,owner,title,snippet)) return false;
        if (id!=-1 && id!=1 && id!=2 && id!=6 && id!=7) throw new ArgumentOutOfRangeException("id");
        var buttons=VisibleButtons(h,owner,id);
        if (buttons.Count>1) throw new InvalidOperationException("Ambiguous owned recovery buttons");
        if (buttons.Count==0) return false;
        // An MB_OK warning may expose a single native control as IDOK or
        // IDCANCEL (observed on both hosted Windows 2025 runners). Only the
        // explicitly expected warning can request this sole-ack mode.
        int actualId=GetDlgCtrlID(buttons[0]);
        if (id==-1 && actualId!=1 && actualId!=2)
            throw new InvalidOperationException("Unexpected sole acknowledgement button");
        // Recheck the prompt and exact control after enumeration.
        if (!HasPrompt(hwnd,owner,title,snippet)) return false;
        var verified=VisibleButtons(h,owner,id);
        if (verified.Count!=1 || verified[0]!=buttons[0] || GetDlgCtrlID(verified[0])!=actualId) return false;
        // Exact owned native button notification; no foreground/global input.
        if (!PostMessageW(h,0x111,new UIntPtr((uint)actualId),verified[0]))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return true;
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
    $failureMarker='VPN startup or recovery failed; direct connection blocked'
    function Wait-OwnedPrompt([string]$Snippet,[int]$Attempts,[int]$Button=0) {
        $deadline=[DateTime]::UtcNow.AddSeconds(35)
        $lastState='expected prompt absent'
        do {
            $app.Refresh()
            if ($app.HasExited) { throw 'Candidate exited before expected recovery prompt' }
            if ($accept.IsCompleted) { throw 'Startup reached direct loopback canary' }
            $dialogs=@([VpnRecoveryDialog]::Find([uint32]$app.Id,$title))
            if ($dialogs.Count -gt 1) { throw 'Multiple owned recovery dialogs' }
            if ($dialogs.Count -eq 1 -and [VpnRecoveryDialog]::HasPrompt($dialogs[0],[uint32]$app.Id,$title,$Snippet)) {
                # The candidate keeps the log open for writing throughout startup.
                $stream=[IO.File]::Open($log,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
                try {
                    $reader=[IO.StreamReader]::new($stream)
                    try { $attemptCount=([regex]::Matches($reader.ReadToEnd(),[regex]::Escape($failureMarker))).Count }
                    finally { $reader.Dispose() }
                } finally { $stream.Dispose() }
                if ($attemptCount -gt $Attempts) { throw 'Recovery retried a route without an explicit retry or valid selection' }
                if ($attemptCount -eq $Attempts) {
                    if ($Button -eq 0) { return $dialogs[0] }
                    if ([VpnRecoveryDialog]::TryClick($dialogs[0],[uint32]$app.Id,$title,$Snippet,$Button)) {
                        Write-Host "Recovery: clicked native button selector $Button at attempt $Attempts ($Snippet)"
                        return $dialogs[0]
                    }
                    $lastState=[VpnRecoveryDialog]::ButtonState($dialogs[0],[uint32]$app.Id,$title,$Snippet)
                }
            }
            Start-Sleep -Milliseconds 100
        } while ([DateTime]::UtcNow -lt $deadline)
        throw "Expected owned recovery prompt/control not observed: $Snippet; attempt=$Attempts button=$Button; controls: $lastState"
    }
    function Invoke-OwnedChoice([string]$Snippet,[int]$Attempts,[int]$Button) {
        $null=Wait-OwnedPrompt $Snippet $Attempts $Button
    }
    $failed='Да — повторить попытку.'
    $choose='Да — попробовать следующий сохранённый сервер'
    $null=Wait-OwnedPrompt $failed 1
    if ($app.MainModule.FileName -ine $candidate) { throw 'Unexpected dialog image' }
    Start-Sleep -Milliseconds 500
    if ($accept.IsCompleted) { throw 'Direct connection before recovery decision' }
    Invoke-OwnedChoice $failed 1 7
    Invoke-OwnedChoice $choose 1 6
    # The warning has exactly one acknowledgement (IDOK or IDCANCEL), never a decision.
    Invoke-OwnedChoice 'Нет другого сохранённого сервера.' 1 -1
    # Returning from this warning, or declining clipboard access below, must
    # not launch a second connection attempt. Never read or set the clipboard.
    Invoke-OwnedChoice $failed 1 7
    Invoke-OwnedChoice $choose 1 7
    Invoke-OwnedChoice 'Скопируйте готовый ключ VPN' 1 7
    Invoke-OwnedChoice $failed 1 6
    Invoke-OwnedChoice $failed 2 2
    if (-not $app.WaitForExit(15000) -or $app.ExitCode -ne 0) { throw 'Cancel did not exit normally' }
    if ($accept.IsCompleted) { throw 'Direct connection after cancelling VPN recovery' }
    if ((Get-ExactFixtureSha256 $vault) -cne $vaultHash -or (Get-ExactFixtureSha256 $profile) -cne $profileHash) {
        throw 'Cancel changed the protected vault or saved session'
    }
    $trace=Get-Content -LiteralPath $log -Raw
    if (([regex]::Matches($trace,[regex]::Escape($failureMarker))).Count -ne 2) {
        throw 'Unexpected final startup attempt count'
    }
    if ($trace -notmatch 'startup settings_loaded=' -or $trace -match 'startup (window_created|toolbar_created|interface_created|page_controller_ready|first_document_loaded)=') {
        throw 'Startup trace does not prove recovery before browser/WebView construction'
    }
    Write-Output 'PASS: unavailable alternate and declined clipboard made no implicit attempts; explicit Retry made exactly one'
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
