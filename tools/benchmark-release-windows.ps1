param([Parameter(Mandatory=$true)][string]$OldExe,[Parameter(Mandatory=$true)][string]$NewExe,[string]$OldVersion='reference',[string]$NewVersion='candidate',[string]$OutputPath='packaging/modernization-benchmark.csv',
 [ValidateSet('legacy','modern')][string]$OldBaselineContract='legacy')
$ErrorActionPreference='Stop'
$rows=[System.Collections.Generic.List[object]]::new()
if (-not ('LiteRustBenchmarkWindow' -as [type])) {
 Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Text;
using System.Runtime.InteropServices;
public static class LiteRustBenchmarkWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    public static uint OwnerOf(IntPtr window) {
        uint id; return GetWindowThreadProcessId(window, out id) == 0 ? 0 : id;
    }
    [UnmanagedFunctionPointer(CallingConvention.Winapi)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private delegate bool EnumWindowCallback(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll", SetLastError=true)] private static extern bool EnumWindows(EnumWindowCallback callback, IntPtr parameter);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    private static extern int GetClassNameW(IntPtr window, StringBuilder text, int maxCount);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    private static extern int GetWindowTextW(IntPtr window, StringBuilder text, int maxCount);

    // Both comparison builds use Tao 0.37.2's default "Window Class" and
    // a fixed LiteRust private-window title. Same-PID helper/pop-up HWNDs
    // are not browser windows. Never select by title or class alone.
    private static bool MatchesExpectedTitle(string title, string[] titles) {
        return titles != null && Array.Exists(titles, expected => String.Equals(expected, title, StringComparison.Ordinal));
    }
    private static bool IsPrivateBrowserWindow(IntPtr window, uint pid, string[] titles) {
        if (window == IntPtr.Zero || OwnerOf(window) != pid || !IsWindowVisible(window)
            || GetWindow(window, 4) != IntPtr.Zero || GetAncestor(window, 2) != window)
            return false;
        var name = new StringBuilder(256);
        if (GetClassNameW(window, name, name.Capacity) == 0 || name.ToString() != "Window Class")
            return false;
        var title = new StringBuilder(256);
        if (GetWindowTextW(window, title, title.Capacity) == 0) return false;
        return MatchesExpectedTitle(title.ToString(), titles) && OwnerOf(window) == pid;
    }
    public static IntPtr[] FindBrowserWindows(uint pid, string[] titles) {
        if (pid == 0 || titles == null || titles.Length == 0) throw new ArgumentException("Invalid benchmark process or titles");
        var windows = new List<IntPtr>();
        EnumWindowCallback callback = (window, parameter) => {
            if (IsPrivateBrowserWindow(window, pid, titles)) windows.Add(window);
            return true;
        };
        if (!EnumWindows(callback, IntPtr.Zero))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return windows.ToArray();
    }
    private static bool IsOnlyBrowserWindow(IntPtr window, uint pid, string[] titles) {
        var matches = FindBrowserWindows(pid, titles);
        return matches.Length == 1 && matches[0] == window && IsPrivateBrowserWindow(window, pid, titles);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)]
    private struct GuiThreadInfo {
        public uint Size, Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rect CaretRect;
    }
    [DllImport("user32.dll")] private static extern bool GetGUIThreadInfo(uint threadId, ref GuiThreadInfo info);
    [DllImport("user32.dll")] private static extern bool IsChild(IntPtr parent, IntPtr child);
    public static IntPtr FocusedChild(IntPtr window) {
        var info = new GuiThreadInfo { Size=(uint)Marshal.SizeOf<GuiThreadInfo>() };
        if (GetForegroundWindow() != window || !GetGUIThreadInfo(0, ref info)
            || info.Active != window || info.Focus == IntPtr.Zero || !IsChild(window, info.Focus))
            return IntPtr.Zero;
        return info.Focus;
    }
    // Same native keyboard input ABI used by the separate release-frame smoke.
    [StructLayout(LayoutKind.Sequential)]
    private struct Input { public uint Type; public InputPayload Payload; }
    [StructLayout(LayoutKind.Explicit)]
    private struct InputPayload {
        [FieldOffset(0)] public KeyboardInput Key;
        [FieldOffset(0)] public MouseInput Mouse;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct KeyboardInput {
        public ushort Key, Scan;
        public uint Flags, Time;
        public UIntPtr Extra;
    }
    [StructLayout(LayoutKind.Sequential)]
    private struct MouseInput {
        public int X, Y;
        public uint Data, Flags, Time;
        public UIntPtr Extra;
    }
    [DllImport("user32.dll", SetLastError=true)] private static extern uint SendInput(uint count, Input[] input, int size);
    [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
    public static void SendNewTab(IntPtr window, uint pid, string[] titles) {
        if (!IsOnlyBrowserWindow(window, pid, titles) || FocusedChild(window) == IntPtr.Zero)
            throw new InvalidOperationException("Benchmark foreground or child focus changed before input");
        foreach (int modifier in new[] { 0x10, 0x11, 0x12, 0x5b, 0x5c }) {
            if (GetAsyncKeyState(modifier) < 0)
                throw new InvalidOperationException("Unexpected modifier already held before benchmark input");
        }
        var events = new Input[4];
        ushort[] keys = { 0x11, 0x54 }; // Ctrl+T only.
        for (int i=0; i<keys.Length; i++) {
            events[i] = new Input { Type=1, Payload=new InputPayload { Key=new KeyboardInput { Key=keys[i] } } };
            events[events.Length-1-i] = new Input { Type=1, Payload=new InputPayload { Key=new KeyboardInput { Key=keys[i], Flags=2 } } };
        }
        if (!IsOnlyBrowserWindow(window, pid, titles) || FocusedChild(window) == IntPtr.Zero)
            throw new InvalidOperationException("Benchmark foreground or child focus changed before input");
        var count=SendInput((uint)events.Length, events, Marshal.SizeOf<Input>());
        if (count != events.Length)
            throw new InvalidOperationException("Benchmark incomplete input: " + count + "/4 events; Win32 " + Marshal.GetLastWin32Error());
    }
}
'@
}
function Resolve-BenchmarkWindow($App, [string]$Label, [string[]]$Titles) {
 # MainWindowHandle can choose another visible same-process window or
 # temporarily return zero. Only a unique actual browser window may settle.
 # All this happens after first document readiness, before activation/input.
 $last=[IntPtr]::Zero
 $stable=0
 for ($poll=0;$poll -le 60;$poll++) {
  $App.Refresh()
  if ($App.HasExited) { throw "Benchmark browser exited during window readiness: $Label" }
  $current=[IntPtr]$App.MainWindowHandle
  $matches=@([LiteRustBenchmarkWindow]::FindBrowserWindows([uint32]$App.Id,$Titles))
  if ($matches.Count -eq 1 -and $matches[0] -ne [IntPtr]::Zero -and [LiteRustBenchmarkWindow]::OwnerOf($matches[0]) -eq $App.Id) {
   if ($last -eq $matches[0]) { $stable++ } else { $last=$matches[0]; $stable=1 }
   if ($stable -ge 5) {
    Write-Host "Benchmark owned window settled: $Label hwnd=$last dotnetMain=$current readinessPolls=$poll"
    return $last
   }
  } else { $last=[IntPtr]::Zero; $stable=0 }
  if ($poll -lt 60) { Start-Sleep -Milliseconds 100 }
 }
 throw "Benchmark owned window readiness timeout: $Label dotnetMain=$current dotnetOwner=$([LiteRustBenchmarkWindow]::OwnerOf($current)) candidates=$($matches -join ',') stableObservations=$stable"
}
function Test-BenchmarkForeground($App, [IntPtr]$Target, [string]$Label, [string[]]$Titles) {
 $App.Refresh()
 if ($App.HasExited) { throw "Benchmark process exited: $Label" }
 $current=[IntPtr]$App.MainWindowHandle
 $owner=[LiteRustBenchmarkWindow]::OwnerOf($Target)
 $matches=@([LiteRustBenchmarkWindow]::FindBrowserWindows([uint32]$App.Id,$Titles))
 # Freeze the native HWND for the entire workload. A heuristic .NET change
 # alone is diagnostic, but losing the real browser identity/uniqueness aborts.
 if ($Target -eq [IntPtr]::Zero -or $owner -ne $App.Id -or $matches.Count -ne 1 -or $matches[0] -ne $Target) {
  throw "Benchmark window owner/identity changed: $Label hwnd=$Target owner=$owner dotnetMain=$current nativeCandidates=$($matches -join ',')"
 }
 return [LiteRustBenchmarkWindow]::GetForegroundWindow() -eq $Target
}
function Wait-BenchmarkForeground($App, [IntPtr]$Target, [string]$Label, $Shell, [string[]]$Titles) {
 # Activation requests can be refused or complete asynchronously. Observe the actual
 # foreground window, not an activation API's return value. Never activate by title.
 for ($i=0;$i -lt 50;$i++) {
  if (Test-BenchmarkForeground $App $Target $Label $Titles) { return }
  if ($i -eq 5) {
   # Keep the original PID-specific mechanism as a bounded alternate request;
   # a true/false return is never treated as evidence of current focus.
   [void]$Shell.AppActivate([int]$App.Id)
  } else {
   [void][LiteRustBenchmarkWindow]::SetForegroundWindow($Target)
  }
  Start-Sleep -Milliseconds 100
 }
 if (-not (Test-BenchmarkForeground $App $Target $Label $Titles)) {
  $fg=[LiteRustBenchmarkWindow]::GetForegroundWindow()
  throw "Benchmark foreground timeout: $Label hwnd=$Target foreground=$fg"
 }
}
function Wait-BenchmarkChildFocus($App, [IntPtr]$Target, [string]$Label, [string[]]$Titles) {
 for ($poll=0;$poll -le 50;$poll++) {
  if (-not (Test-BenchmarkForeground $App $Target $Label $Titles)) { throw "Benchmark foreground lost: $Label hwnd=$Target" }
  $child=[LiteRustBenchmarkWindow]::FocusedChild($Target)
  if ($child -ne [IntPtr]::Zero) { return $child }
  if ($poll -lt 50) { Start-Sleep -Milliseconds 100 }
 }
 throw "Benchmark child focus timeout: $Label hwnd=$Target"
}
function Get-BenchmarkLogCounts([string]$Log) {
 $content=Get-Content -LiteralPath $Log -Raw
 return @{
  Shortcuts=[regex]::Matches($content,'(?m)^Shortcut dispatched: new_tab\r?$').Count
  Documents=[regex]::Matches($content,'(?m)^New tab document ready\r?$').Count
 }
}
$keys=New-Object -ComObject WScript.Shell
$temp=[IO.Path]::TrimEndingDirectorySeparator((Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path)
# Historical release jobs still compare the pinned 0.16.0-alpha.2 binary.
# Modern stable comparisons must opt into its reviewed log/caption contract.
# Select once, never probe alternate paths/titles or infer the contract from a label.
$oldLogName=if ($OldBaselineContract -eq 'modern') {'private-startup.log'} else {'startup.log'}
foreach($version in @(@($OldVersion,$OldExe,$oldLogName),@($NewVersion,$NewExe,'private-startup.log'))){
 for($repeat=1;$repeat -le 3;$repeat++){
  # One clean, non-user profile per run, just as for the startup-only benchmark.
  # Start-Process -Environment changes only the child; no shared LOCALAPPDATA edits.
  $runRoot=(New-Item -ItemType Directory -Path (Join-Path $temp ('literust-release-benchmark-' + [Guid]::NewGuid().ToString('N')))).FullName
  $log=Join-Path $runRoot "LiteRustBrowser/diagnostics/$($version[2])"
  $label="version=$($version[0]) repeat=$repeat"
  # Preserve the exact private-window captions for the selected contract.
  # A modern stable baseline uses the same contract as the candidate.
  [string[]]$titles=if ($version[2] -eq 'startup.log') { @('LiteRust 0.16-alpha.2 — приватное окно') }
      else { @('LiteRust — приватное окно','LiteRust — private window') }
  $app=$null
  try {
   $clock=[Diagnostics.Stopwatch]::StartNew()
   $app=Start-Process $version[1] -ArgumentList '--profile main --private --vpn-off' -Environment @{LOCALAPPDATA=$runRoot} -PassThru
   $label+=" pid=$($app.Id)"
   $ready=$false
   for($i=0;$i -lt 150;$i++){Start-Sleep -Milliseconds 200;$app.Refresh();if($app.HasExited){throw "Benchmark browser exited: $label"};if($app.MainWindowHandle -ne 0 -and (Test-Path -LiteralPath $log) -and (Get-Content -LiteralPath $log -Raw) -match 'Main toolbar IPC ready'){$ready=$true;break}}
   if(-not $ready){throw "Benchmark startup timed out: $label"}
   $startup=$clock.Elapsed.TotalMilliseconds
   $startupHandle=[IntPtr]$app.MainWindowHandle
   Write-Host "Benchmark ready: $label dotnetMain=$startupHandle"
   # Do not confound startup-to-toolbar metric with first page/focus readiness.
   for ($poll=0;$poll -le 120;$poll++) {
    if ($app.HasExited) { throw "Benchmark browser exited before first document: $label" }
    $counts=Get-BenchmarkLogCounts $log
    if ($counts.Documents -gt 0) { break }
    if ($poll -lt 120) { Start-Sleep -Milliseconds 100 }
   }
   if ($counts.Documents -lt 1) { throw "Benchmark first document timeout: $label" }
   $handle=Resolve-BenchmarkWindow $app $label $titles
   Wait-BenchmarkForeground $app $handle $label $keys $titles
   Start-Sleep -Seconds 1
   Wait-BenchmarkForeground $app $handle $label $keys $titles
   $child=Wait-BenchmarkChildFocus $app $handle $label $titles
   $initial=Get-BenchmarkLogCounts $log
   if ($initial.Shortcuts -ne 0) { throw "Unexpected initial benchmark shortcut dispatch: $label" }
   Write-Host "Benchmark input target: $label hwnd=$handle focusedChild=$child initialDocuments=$($initial.Documents)"
   $tabsClock=[Diagnostics.Stopwatch]::StartNew()
   for ($command=1;$command -le 4;$command++){
    # No reactivation, other keys, or retrying a command during a sample.
    $child=Wait-BenchmarkChildFocus $app $handle "$label command=$command" $titles
    $prior=Get-BenchmarkLogCounts $log
    if ($prior.Shortcuts-$initial.Shortcuts -ne $command-1) { throw "Unexpected shortcut dispatch before benchmark input: $label command=$command" }
    [LiteRustBenchmarkWindow]::SendNewTab($handle,[uint32]$app.Id,$titles)
    Start-Sleep -Milliseconds 750
    # Acknowledgements must precede the next input; allow slow real WebView2
    # creation, but do not substitute a simulated or partially delivered workload.
    for ($poll=0;$poll -le 80;$poll++) {
     if (-not (Test-BenchmarkForeground $app $handle "$label command=$command" $titles)) {
      throw "Benchmark foreground lost: $label command=$command hwnd=$handle"
     }
     $counts=Get-BenchmarkLogCounts $log
     $dispatches=$counts.Shortcuts-$initial.Shortcuts
     $documents=$counts.Documents-$initial.Documents
     if ($dispatches -gt $command) { throw "Benchmark duplicate shortcut dispatch: $label command=$command observed=$dispatches" }
     if ($dispatches -eq $command -and $counts.Documents -gt $prior.Documents) { break }
     if ($poll -lt 80) { Start-Sleep -Milliseconds 100 }
    }
    if ($dispatches -ne $command) { throw "Benchmark shortcut dispatch mismatch: $label command=$command observed=$dispatches" }
    if ($counts.Documents -le $prior.Documents) { throw "Benchmark new-tab document timeout: $label command=$command observed=$documents" }
    Write-Host "Benchmark command verified: $label command=$command focus=$child dispatches=$dispatches documents=$documents acknowledgementPolls=$poll"
   }
   $openElapsed=$tabsClock.Elapsed.TotalMilliseconds
   Start-Sleep -Seconds 3
   $final=Get-BenchmarkLogCounts $log
   if ($final.Shortcuts-$initial.Shortcuts -ne 4 -or $final.Documents-$initial.Documents -lt 4) {
    throw "Benchmark final dispatch/document mismatch: $label"
   }
   Write-Host "Benchmark verified: $label four new-tab shortcuts and fresh document-title acknowledgements for each"
   for($sample=1;$sample -le 3;$sample++){
    if (-not (Test-BenchmarkForeground $app $handle "$label sample=$sample" $titles)) { throw "Benchmark foreground lost during sampling: $label" }
    $rootStarted=$app.StartTime
    # Windows retains parent PIDs after parents exit and may reuse them for our browser.
    # Older unrelated processes must not be mistaken for its descendants.
    $all=@(Get-CimInstance Win32_Process | Where-Object { $_.CreationDate -ge $rootStarted.AddMilliseconds(-1) })
    $ids=[Collections.Generic.HashSet[int]]::new();[void]$ids.Add($app.Id)
    $born=@{};$born[[int]$app.Id]=$rootStarted
    do{$changed=$false;foreach($item in $all){if($ids.Contains([int]$item.ParentProcessId) -and $item.CreationDate -ge $born[[int]$item.ParentProcessId].AddMilliseconds(-1) -and $ids.Add([int]$item.ProcessId)){$born[[int]$item.ProcessId]=$item.CreationDate;$changed=$true}}}while($changed)
    [long]$privateBytes=0;[long]$workingBytes=0;$count=0
    foreach($childId in $ids){
     try {
      $process=Get-Process -Id $childId -ErrorAction Stop
      if ([math]::Abs(($process.StartTime-$born[[int]$childId]).TotalMilliseconds) -ge 1) { continue }
      $privateSize=$process.PrivateMemorySize64; $workingSize=$process.WorkingSet64
      if ($null -eq $privateSize -or $null -eq $workingSize) { continue }
      $privateBytes+=$privateSize; $workingBytes+=$workingSize; $count++
     } catch { } # A process may exit or be inaccessible after inventory.
    }
    $complete=$count -eq $ids.Count
    $rows.Add([pscustomobject]@{Version=$version[0];Scenario='5 private internal tabs; verified native Ctrl+T; fresh profile';Repeat=$repeat;Sample=$sample;StartupReadyMs=[math]::Round($startup);FourTabCommandsMs=[math]::Round($openElapsed);PrivateMiB=if($complete){[math]::Round($privateBytes/1MB,2)};SumWorkingSetMiB=if($complete){[math]::Round($workingBytes/1MB,2)};Processes=$count})
    Start-Sleep -Seconds 2
   }
  } catch {
   Write-Host "Benchmark failure: $label"
   if (Test-Path -LiteralPath $log) {
    # Print only fixed fixture markers, not arbitrary browser/user log content.
    Get-Content -LiteralPath $log | Where-Object { $_ -match '^(Main toolbar IPC ready|New tab document ready|Shortcut dispatched: new_tab|startup [a-z_]+=[0-9]+us)$' } | Write-Host
   }
   throw
  } finally {
   if ($null -ne $app) {
    if (-not $app.HasExited) {
     [void]$app.CloseMainWindow()
     if (-not $app.WaitForExit(15000)) {
      $app.Kill()
      if (-not $app.WaitForExit(10000)) { throw "Benchmark process did not exit; fixture retained: $label" }
     }
    }
    $app.Dispose()
   }
   # WebView2 child handles can outlive the root process briefly. Retry only
   # cleanup of this generated directory, never kill an unrelated process.
   for ($attempt=0;$attempt -lt 10;$attempt++) {
    $resolved=(Resolve-Path -LiteralPath $runRoot).Path
    $entry=Get-Item -LiteralPath $resolved -Force
    if ([IO.Path]::GetDirectoryName($resolved) -ne $temp -or [IO.Path]::GetFileName($resolved) -notmatch '^literust-release-benchmark-[a-f0-9]{32}$' -or
        -not $entry.PSIsContainer -or ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
     throw 'Benchmark fixture path changed; refusing cleanup'
    }
    if (Get-ChildItem -LiteralPath $resolved -Recurse -Force -Attributes ReparsePoint | Select-Object -First 1) {
     throw "Benchmark fixture contains a reparse point; retained rather than following it: $label"
    }
    try { Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop; break }
    catch {
     if ($attempt -eq 9) { throw "Benchmark fixture cleanup failed; retained for inspection: $resolved ($($_.Exception.Message))" }
     if (-not (Test-Path -LiteralPath $runRoot)) { break }
     Start-Sleep -Milliseconds 500
    }
   }
  }
  Start-Sleep -Seconds 2
 }
}
# Export-Csv stringifies numbers with the current culture. Keep the existing
# UTF-8 CSV/columns portable to decimal-comma locales, including ru-RU.
$previousCulture=[Globalization.CultureInfo]::CurrentCulture
try {
 [Globalization.CultureInfo]::CurrentCulture=[Globalization.CultureInfo]::InvariantCulture
 $rows | Export-Csv -NoTypeInformation -Encoding utf8 $OutputPath
} finally { [Globalization.CultureInfo]::CurrentCulture=$previousCulture }
# Format-Table truncates memory columns to the runner's console width.
# Emit the same measured rows as the CSV; JSON null is unavailable, never zero.
foreach ($row in $rows) { Write-Output ('Benchmark row: ' + (ConvertTo-Json -InputObject $row -Compress)) }
Write-Output 'Missing memory totals mean the identified tree could not be fully sampled. PrivateMiB is committed private memory. Summed working sets double-count shared pages. Startup includes a 200ms polling interval. Tab-command elapsed time includes the deliberate waits and per-command document-title acknowledgements; not comparable to the former unacknowledged WScript.SendKeys metric. This is a CI internal-page scenario, not a general browsing benchmark.'
