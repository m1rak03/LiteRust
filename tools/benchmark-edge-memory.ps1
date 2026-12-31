# Read-only Windows counters on a disposable runner; never point either browser at an existing profile.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$LiteRustExe,
    [Parameter(Mandatory)][string]$EdgeExe,
    [Parameter(Mandatory)][string]$OutputDir
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or !$env:RUNNER_TEMP) { throw 'Use an isolated Windows CI runner.' }
$lite = (Resolve-Path -LiteralPath $LiteRustExe).Path
$edge = (Resolve-Path -LiteralPath $EdgeExe).Path
if ([IO.Path]::GetFileName($lite) -ne 'literust-browser.exe' -or [IO.Path]::GetFileName($edge) -ne 'msedge.exe') {
    throw 'Expected the installed LiteRust and Edge executables.'
}
$out = [IO.Directory]::CreateDirectory([IO.Path]::GetFullPath($OutputDir)).FullName
foreach ($f in 'edge-memory.json','edge-memory.csv') {
    if (Test-Path -LiteralPath (Join-Path $out $f)) { throw "Refusing to replace $f" }
}
$root = (New-Item -ItemType Directory -Path (Join-Path $env:RUNNER_TEMP ('literust-edge-ram-' + [guid]::NewGuid().ToString('N')))).FullName
$python = (Get-Command python.exe -CommandType Application | Select-Object -First 1).Source
# A fresh port and unguessable URL per launch, identical document bytes in each run.
# No internet assets or automation/debug interface in either browser. The fixture
# independently observes JS execution and visibility after two animation frames.
$serverCode = @'
import hashlib, json, os, sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
root, nonce = Path(sys.argv[1]), sys.argv[2]
prefix = "/" + nonce + "/"
page = ("""<!doctype html><meta charset=utf-8><title>LiteRust benchmark article</title>
<link rel=icon href="data:,"><style>body{font:16px system-ui;max-width:68ch;margin:2rem auto}li{line-height:1.65}</style>
<h1>Controlled browser comparison</h1><ol>""" +
        "".join(f"<li>Offline article paragraph {n:03d}: the same content in each browser.</li>" for n in range(100)) +
        """</ol><script>
function signal(){
 const loaded=document.readyState==='complete' && document.querySelectorAll('li').length===100;
 const visible=document.visibilityState==='visible' && innerWidth>0 && innerHeight>0;
 if(loaded)fetch(visible?'visible':'hidden',{cache:'no-store'}).catch(()=>{});
}
addEventListener('load',()=>requestAnimationFrame(()=>requestAnimationFrame(()=>{
 signal();setInterval(signal,1000);document.addEventListener('visibilitychange',signal)
})));
</script>""").encode("utf-8")
state = {"documents":0, "ticks":0, "visible":False, "last":0.0}
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def reply(self, status, media, body):
        self.send_response(status)
        self.send_header("Content-Type", media)
        self.send_header("Content-Length",str(len(body)))
        self.send_header("Cache-Control","no-store")
        self.send_header("Content-Security-Policy","default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; connect-src 'self'; base-uri 'none'; form-action 'none'")
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        if self.headers.get("Host") != "127.0.0.1:"+str(self.server.server_port):
            return self.reply(404,"text/plain",b"")
        if self.path == prefix+"article":
            state["documents"] += 1
            return self.reply(200,"text/html; charset=utf-8",page)
        if self.path in (prefix+"visible",prefix+"hidden"):
            state.update(visible=self.path.endswith("/visible"),last=time.monotonic(),ticks=state["ticks"]+1)
            return self.reply(200,"text/plain",b"")
        if self.path == prefix+"probe" and self.headers.get("X-Fixture-Controller")==nonce:
            report=dict(state, age=time.monotonic()-state["last"], sha256=hashlib.sha256(page).hexdigest())
            return self.reply(200,"application/json",json.dumps(report).encode("ascii"))
        return self.reply(404,"text/plain",b"")
with ThreadingHTTPServer(("127.0.0.1",0),Handler) as server:
    temp=root/"port.tmp"
    temp.write_text(str(server.server_port),encoding="ascii")
    os.replace(temp,root/"port.txt")
    server.serve_forever()
'@
$serverFile = Join-Path $root 'loopback.py'
[IO.File]::WriteAllText($serverFile, $serverCode)
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class EdgeComparisonWindow {
    private delegate bool EnumCallback(IntPtr w, IntPtr p);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumCallback cb, IntPtr p);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr w, uint cmd);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr w, StringBuilder name, int n);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr w, StringBuilder title, int n);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
    public static IntPtr[] Find(uint pid, bool edge) {
        var accepted = new List<IntPtr>();
        EnumCallback cb = (w,p) => {
            uint owner; GetWindowThreadProcessId(w,out owner);
            if(owner != pid || !IsWindowVisible(w) || GetWindow(w,4)!=IntPtr.Zero) return true;
            var name=new StringBuilder(256); var title=new StringBuilder(512);
            GetClassName(w,name,name.Capacity); GetWindowText(w,title,title.Capacity);
            if (edge ? name.ToString()=="Chrome_WidgetWin_1" && title.ToString().Contains("LiteRust benchmark article")
                     : name.ToString()=="Window Class" && title.ToString().StartsWith("LiteRust ", StringComparison.Ordinal))
                accepted.Add(w);
            return true;
        };
        if(!EnumWindows(cb,IntPtr.Zero)) throw new InvalidOperationException("Cannot enumerate native windows.");
        return accepted.ToArray();
    }
}
'@
function Start-OwnedProcess([string]$Exe, [string[]]$Arguments, [hashtable]$EnvOverrides) {
    $pi = [Diagnostics.ProcessStartInfo]::new()
    $pi.FileName=$Exe; $pi.UseShellExecute=$false; $pi.CreateNoWindow=$true
    foreach ($v in $Arguments) { $pi.ArgumentList.Add($v) }
    # Disable inherited debug, testing, profile and WebView override knobs.
    foreach ($k in @($pi.Environment.Keys)) {
        if ($k -match '^(WEBVIEW2_|LITERUST_)') { [void]$pi.Environment.Remove($k) }
    }
    foreach ($k in $EnvOverrides.Keys) { $pi.Environment[$k]=$EnvOverrides[$k] }
    return [Diagnostics.Process]::Start($pi)
}
function Get-Inventory([Diagnostics.Process]$App) {
    if ($App.HasExited) { throw 'Browser root exited; cannot measure a surrogate process.' }
    $all=@(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate,Name)
    $byId=@{}; $children=@{}
    foreach ($p in $all) {
        $id=[int]$p.ProcessId; $pp=[int]$p.ParentProcessId
        $byId[$id]=$p
        if (!$children.ContainsKey($pp)) { $children[$pp]=[Collections.Generic.List[int]]::new() }
        $children[$pp].Add($id)
    }
    # The live root handle and exact PID establish identity; permit modest
    # DMTF/.NET timestamp conversion precision differences. Each census compares
    # exact CIM creation times for the complete tree before and after sampling.
    $rid=$App.Id
    if (!$byId.ContainsKey($rid) -or
        [Math]::Abs(($byId[$rid].CreationDate.ToUniversalTime()-$App.StartTime.ToUniversalTime()).TotalMilliseconds) -gt 100 -or $App.HasExited) { throw 'Root identity mismatch.' }
    $queue=[Collections.Generic.Queue[int]]::new(); $queue.Enqueue($rid); $found=@{}
    while ($queue.Count) {
        $id=$queue.Dequeue(); if ($found.ContainsKey($id)) { throw 'Cycle in process tree.' }
        $p=$byId[$id]
        $found[$id]=[pscustomobject]@{pid=$id;parent=[int]$p.ParentProcessId;name=[string]$p.Name;born=$p.CreationDate.ToUniversalTime().Ticks}
        if ($children.ContainsKey($id)) { foreach($c in $children[$id]) {
            if ($byId[$c].CreationDate -ge $p.CreationDate) { $queue.Enqueue($c) }
        } }
    }
    return $found
}
function Get-TreeKey([hashtable]$Inventory) {
    return (($Inventory.Values | Sort-Object pid | ForEach-Object { "$($_.pid):$($_.parent):$($_.born)" }) -join ',')
}
function Test-Window([Diagnostics.Process]$App, [bool]$IsEdgeRun, [IntPtr]$Expected, [switch]$Activate) {
    if ($App.HasExited) { return $false }
    $windows=@([EdgeComparisonWindow]::Find([uint32]$App.Id,$IsEdgeRun))
    if ($windows.Count -ne 1 -or ($Expected -ne [IntPtr]::Zero -and $windows[0] -ne $Expected)) { return $false }
    if ($Activate -and [EdgeComparisonWindow]::GetForegroundWindow() -ne $windows[0]) {
        [void][EdgeComparisonWindow]::SetForegroundWindow($windows[0])
        if ([EdgeComparisonWindow]::GetForegroundWindow() -ne $windows[0]) { [void]$shell.AppActivate($App.Id) }
    }
    return [EdgeComparisonWindow]::GetForegroundWindow() -eq $windows[0]
}
function Read-SharedText([string]$Path) {
    # The actual browser holds startup.log open for writing throughout the
    # session. Match its shared-read contract without closing the browser.
    $stream=[IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
    try {
        $reader=[IO.StreamReader]::new($stream)
        try { return $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}
function Read-Probe([string]$Base, [string]$Token) {
    return Invoke-RestMethod -NoProxy -Uri ($Base+'probe') -Headers @{'X-Fixture-Controller'=$Token} -TimeoutSec 3
}
function Test-Visible($Probe) {
    return $Probe.documents -eq 1 -and $Probe.ticks -ge 2 -and $Probe.visible -eq $true -and $Probe.age -lt 4 -and $Probe.sha256 -match '^[a-f0-9]{64}$'
}
function Read-Sample([Diagnostics.Process]$App, [string]$Engine) {
    # A PID without matching creation time is not the same process. Require the entire
    # before/after census to match, plus exactly one complete raw counter for every PID.
    $before=Get-Inventory $App
    $perf=@(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess,PrivateBytes,WorkingSetPrivate)
    $after=Get-Inventory $App
    if ((Get-TreeKey $before) -cne (Get-TreeKey $after)) { throw 'Process inventory changed inside a sample.' }
    if (@($before.Values | Where-Object name -eq $Engine).Count -lt 2) { throw 'Expected Chromium browser and renderer processes.' }
    $seen=@{}; [long]$resident=0; [long]$committed=0; $details=@()
    foreach ($p in $perf) {
        $id=[int]$p.IDProcess
        if (!$before.ContainsKey($id)) { continue }
        if ($seen.ContainsKey($id) -or $null -eq $p.WorkingSetPrivate -or $null -eq $p.PrivateBytes -or
            [long]$p.PrivateBytes -le 0 -or [long]$p.WorkingSetPrivate -lt 0) { throw "Missing or ambiguous memory counters for owned PID $id." }
        $seen[$id]=$true; $row=$before[$id]
        $resident += [long]$p.WorkingSetPrivate; $committed += [long]$p.PrivateBytes
        $details += [ordered]@{pid=$id;parentPid=$row.parent;createdUtcTicks=$row.born;image=$row.name;privateWorkingSetBytes=[long]$p.WorkingSetPrivate;privateCommitBytes=[long]$p.PrivateBytes}
    }
    if ($seen.Count -ne $before.Count) { throw "Counter coverage $($seen.Count)/$($before.Count); refusing partial result." }
    return [ordered]@{privateWorkingSetBytes=$resident; privateCommitBytes=$committed; processCount=$seen.Count; processes=$details}
}
function Read-CompleteSample([Diagnostics.Process]$App, [string]$Engine, [bool]$IsEdgeRun, [IntPtr]$Hwnd, [string]$Base, [string]$Token) {
    # A short-lived GPU/utility process can start or leave between the two
    # inventories. Discard that entire observation; never sum a partial tree.
    # The same bounded reacquisition policy applies to both browsers.
    for ($attempt=1; $attempt -le 4; $attempt++) {
        if (!(Test-Window $App $IsEdgeRun $Hwnd) -or !(Test-Visible (Read-Probe $Base $Token))) {
            throw 'Foreground or page readiness lost before sample.'
        }
        try {
            $measurement=Read-Sample $App $Engine
        } catch {
            if ($_.Exception.Message -cne 'Process inventory changed inside a sample.') { throw }
            if (!(Test-Window $App $IsEdgeRun $Hwnd) -or !(Test-Visible (Read-Probe $Base $Token))) {
                throw 'Foreground or page readiness lost during rejected sample.'
            }
            Write-Host "Rejected census: transient process-tree change (attempt $attempt/4); no data recorded."
            if ($attempt -eq 4) { throw }
            Start-Sleep -Milliseconds 500
            continue
        }
        if (!(Test-Window $App $IsEdgeRun $Hwnd) -or !(Test-Visible (Read-Probe $Base $Token))) {
            throw 'Foreground or page readiness lost after sample.'
        }
        $measurement['rejectedCensusAttempts']=$attempt-1
        return $measurement
    }
    throw 'No complete memory sample.'
}
function Close-Owned([Diagnostics.Process]$App) {
    if ($null -ne $App) {
        try { if (!$App.HasExited) { $App.Kill($true); if (!$App.WaitForExit(12000)) { throw 'Isolated process did not exit.' } } }
        finally { $App.Dispose() }
    }
}
$shell=New-Object -ComObject WScript.Shell
$rows=[Collections.Generic.List[object]]::new(); $proof=[Collections.Generic.List[object]]::new()
$runtimeVersion=$null; $fixtureSha=$null; $liteVersion=$null
foreach ($pair in 1..4) {
    $order=if ($pair % 2) { @('LiteRust','Edge') } else { @('Edge','LiteRust') }
    foreach ($role in $order) {
        $isEdgeRun=$role -eq 'Edge'; $token=[guid]::NewGuid().ToString('N')
        $local=(New-Item -ItemType Directory -Path (Join-Path $root $token)).FullName
        $server=$null; $app=$null
        try {
            $server=Start-OwnedProcess $python @('-I','-B',$serverFile,$local,$token) @{}
            $portFile=Join-Path $local 'port.txt'
            for ($wait=0; $wait -lt 100 -and !(Test-Path -LiteralPath $portFile) -and !$server.HasExited; $wait++) { Start-Sleep -Milliseconds 100 }
            $port=[int][IO.File]::ReadAllText($portFile)
            if ($server.HasExited -or $port -lt 1 -or $port -gt 65535) { throw 'Loopback fixture failed to start.' }
            $base="http://127.0.0.1:$port/$token/"; $url=$base+'article'
            # Normal production browser configurations: the page uses only this
            # loopback server (CSP enforced); no external pages intentionally
            # opened. Do not inject asymmetric engine/network flags. Windows
            # and each product's own background services retain normal defaults.
            $envs=@{LOCALAPPDATA=$local}
            if ($isEdgeRun) {
                $app=Start-OwnedProcess $edge @("--user-data-dir=$local\Edge",'--no-first-run','--no-default-browser-check','--start-maximized',$url) $envs
            } else {
                $dir=(New-Item -ItemType Directory -Path (Join-Path $local 'LiteRustBrowser')).FullName
                $data=@{tabs=@(@{id=1;url=$url;title='LiteRust benchmark article'}); active=0; account_prompt_seen=$true; browser_settings=@{startup='restore'}}
                [IO.File]::WriteAllText((Join-Path $dir 'browser-data.json'),($data | ConvertTo-Json -Depth 6 -Compress))
                $app=Start-OwnedProcess $lite @('--profile','main','--vpn-off') $envs
            }
            $hwnd=[IntPtr]::Zero
            for ($wait=0;$wait -lt 120;$wait++) {
                if ($app.HasExited) { throw "$role exited before readiness." }
                $owned=Test-Window $app $isEdgeRun ([IntPtr]::Zero) -Activate
                $probe=Read-Probe $base $token
                if ($owned -and (Test-Visible $probe)) { $hwnd=[EdgeComparisonWindow]::GetForegroundWindow(); break }
                Start-Sleep -Milliseconds 250
            }
            if ($hwnd -eq [IntPtr]::Zero) { throw "$role not ready: visible owned foreground window or active article missing (documents=$($probe.documents), ticks=$($probe.ticks), visible=$($probe.visible))." }
            if (!$isEdgeRun) {
                $log=Read-SharedText (Join-Path $local 'LiteRustBrowser/diagnostics/startup.log')
                $v=[regex]::Match($log,'(?m)^WebView2 Runtime available: ([^\r\n]+)').Groups[1].Value
                if (!$v -or ($runtimeVersion -and $runtimeVersion -ne $v)) { throw 'Missing or changed WebView2 Runtime version.' }
                $runtimeVersion=$v
                # Normal startup's immutable Cargo package version (not optional PE metadata).
                $packageVersion=[regex]::Match($log,'(?m)^LiteRust ([0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.\-]+)?) startup\r?$').Groups[1].Value
                if (!$packageVersion -or ($liteVersion -and $liteVersion -cne $packageVersion)) { throw 'Missing or changed LiteRust package version.' }
                $liteVersion=$packageVersion
            }
            if ($fixtureSha -and $fixtureSha -cne $probe.sha256) { throw 'Different HTML bytes across runs.' }
            $fixtureSha=$probe.sha256
            Start-Sleep -Seconds 6
            foreach ($sample in 1..3) {
                $measurement=Read-CompleteSample $app $(if ($isEdgeRun) {'msedge.exe'} else {'msedgewebview2.exe'}) $isEdgeRun $hwnd $base $token
                $row=[pscustomobject][ordered]@{browser=$role;pair=$pair;position=[Array]::IndexOf($order,$role)+1;sample=$sample;rootPid=$app.Id;processCount=$measurement.processCount;privateWorkingSetBytes=$measurement.privateWorkingSetBytes;privateCommitBytes=$measurement.privateCommitBytes;rejectedCensusAttempts=$measurement.rejectedCensusAttempts}
                $rows.Add($row);$proof.Add([ordered]@{row=$row;processes=$measurement.processes})
                if ($sample -lt 3) { Start-Sleep -Seconds 1 }
            }
            Write-Host "Validated $role pair $pair, 3 samples, SHA256(HTML)=$fixtureSha"
        } finally {
            try { Close-Owned $app } finally { Close-Owned $server }
        }
    }
}
if ($rows.Count -ne 24) { throw 'Incomplete paired comparison.' }
$os=Get-CimInstance Win32_OperatingSystem; $machine=Get-CimInstance Win32_ComputerSystem
$report=[ordered]@{
    schema=1;utc=(Get-Date).ToUniversalTime().ToString('o');os=$os.Caption;osBuild=$os.BuildNumber
    cpu=@((Get-CimInstance Win32_Processor).Name);logicalProcessors=$machine.NumberOfLogicalProcessors;systemRamBytes=[long]$machine.TotalPhysicalMemory
    liteRustVersion=$liteVersion;liteRustSha256=(Get-FileHash -Algorithm SHA256 -LiteralPath $lite).Hash.ToLowerInvariant()
    edgeVersion=(Get-Item -LiteralPath $edge).VersionInfo.ProductVersion;edgeSha256=(Get-FileHash -Algorithm SHA256 -LiteralPath $edge).Hash.ToLowerInvariant()
    webView2Runtime=$runtimeVersion;pageSha256=$fixtureSha;workload='One visible local article, 100 rows, fresh ordinary profiles, maximized foreground window; private mode/VPN off. Page loads only loopback assets; no external pages intentionally opened. Product background services and GPU policy retain normal defaults.'
    sampling='4 counterbalanced pairs; 6 seconds settled after readiness; 3 complete foreground process-tree samples per launch spaced >=1s. Changed process censuses are discarded, at most 3 reacquisitions per sample, with unchanged page and foreground proof; rejections are counted. Private resident working set excludes shared pages. Private commit is not resident RAM.'
    samples=$proof
}
$rows | Export-Csv -LiteralPath (Join-Path $out 'edge-memory.csv') -NoTypeInformation
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $out 'edge-memory.json') -Encoding utf8NoBOM
Get-Content -LiteralPath (Join-Path $out 'edge-memory.csv')
