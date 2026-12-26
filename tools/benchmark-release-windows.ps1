param([Parameter(Mandatory=$true)][string]$OldExe,[Parameter(Mandatory=$true)][string]$NewExe,[string]$OldVersion='reference',[string]$NewVersion='candidate',[string]$OutputPath='packaging/modernization-benchmark.csv')
$ErrorActionPreference='Stop'
$rows=[System.Collections.Generic.List[object]]::new()
if (-not ('LiteRustBenchmarkWindow' -as [type])) {
 Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LiteRustBenchmarkWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
    public static uint OwnerOf(IntPtr window) {
        uint id; return GetWindowThreadProcessId(window, out id) == 0 ? 0 : id;
    }
}
'@
}
function Test-BenchmarkForeground($App, [IntPtr]$Target, [string]$Label) {
 $App.Refresh()
 if ($App.HasExited) { throw "Benchmark process exited: $Label" }
 $owner=[LiteRustBenchmarkWindow]::OwnerOf($Target)
 if ($Target -eq [IntPtr]::Zero -or [IntPtr]$App.MainWindowHandle -ne $Target -or $owner -ne $App.Id) {
  throw "Benchmark window owner changed: $Label hwnd=$Target owner=$owner"
 }
 return [LiteRustBenchmarkWindow]::GetForegroundWindow() -eq $Target
}
function Wait-BenchmarkForeground($App, [IntPtr]$Target, [string]$Label, $Shell) {
 # Activation requests can be refused or complete asynchronously. Observe the actual
 # foreground window, not an activation API's return value. Never activate by title.
 for ($i=0;$i -lt 50;$i++) {
  if (Test-BenchmarkForeground $App $Target $Label) { return }
  if ($i -eq 5) {
   # Keep the original PID-specific mechanism as a bounded alternate request;
   # a true/false return is never treated as evidence of current focus.
   [void]$Shell.AppActivate([int]$App.Id)
  } else {
   [void][LiteRustBenchmarkWindow]::SetForegroundWindow($Target)
  }
  Start-Sleep -Milliseconds 100
 }
 if (-not (Test-BenchmarkForeground $App $Target $Label)) {
  $fg=[LiteRustBenchmarkWindow]::GetForegroundWindow()
  throw "Benchmark foreground timeout: $Label hwnd=$Target foreground=$fg"
 }
}
$keys=New-Object -ComObject WScript.Shell
foreach($version in @(@($OldVersion,$OldExe,'startup.log'),@($NewVersion,$NewExe,'private-startup.log'))){
 for($repeat=1;$repeat -le 3;$repeat++){
  $logName=$version[2]
  $log="$env:LOCALAPPDATA/LiteRustBrowser/diagnostics/$logName"
  Remove-Item $log -ErrorAction SilentlyContinue
  $clock=[Diagnostics.Stopwatch]::StartNew()
  $app=Start-Process $version[1] -ArgumentList '--private' -PassThru
  try {
   $ready=$false
   for($i=0;$i -lt 150;$i++){Start-Sleep -Milliseconds 200;$app.Refresh();if($app.HasExited){throw 'Benchmark browser exited'};if($app.MainWindowHandle -ne 0 -and (Test-Path $log) -and (Get-Content $log -Raw) -match 'Main toolbar IPC ready'){$ready=$true;break}}
   if(-not $ready){throw 'Benchmark startup timed out'}
   $startup=$clock.Elapsed.TotalMilliseconds
   $handle=[IntPtr]$app.MainWindowHandle
   $label="version=$($version[0]) repeat=$repeat pid=$($app.Id)"
   Write-Host "Benchmark ready: $label hwnd=$handle"
   Wait-BenchmarkForeground $app $handle $label $keys
   Start-Sleep -Seconds 1
   Wait-BenchmarkForeground $app $handle $label $keys
   $pattern='(?m)^Shortcut dispatched: new_tab\r?$'
   $before=[regex]::Matches((Get-Content -LiteralPath $log -Raw),$pattern).Count
   $tabsClock=[Diagnostics.Stopwatch]::StartNew()
   for ($command=1;$command -le 4;$command++){
    # Do not reacquire focus or repeat keys inside a timed sample.
    if (-not (Test-BenchmarkForeground $app $handle $label)) {
     throw "Benchmark foreground lost: $label command=$command hwnd=$handle"
    }
    $keys.SendKeys('^t');Start-Sleep -Milliseconds 750
   }
   $openElapsed=$tabsClock.Elapsed.TotalMilliseconds
   Start-Sleep -Seconds 3
   # Both supported benchmark binaries log one fixed line per dispatched shortcut.
   # Wait outside the timed interval; never resend a key or claim a partial sample.
   for ($poll=0;;$poll++) {
    $after=[regex]::Matches((Get-Content -LiteralPath $log -Raw),$pattern).Count
    if ($after-$before -ge 4 -or $poll -ge 20) { break }
    if ($app.HasExited) { throw "Benchmark process exited before dispatch confirmation: $label" }
    Start-Sleep -Milliseconds 100
   }
   if ($after-$before -ne 4) { throw "Benchmark shortcut dispatch mismatch: $label expected=4 observed=$($after-$before)" }
   Write-Host "Benchmark verified: $label four new-tab shortcuts dispatched; extra acknowledgement polls=$poll"
   for($sample=1;$sample -le 3;$sample++){
    $app.Refresh()
    if($app.HasExited){throw 'Benchmark browser exited before sampling'}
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
    $rows.Add([pscustomobject]@{Version=$version[0];Scenario='5 private internal tabs; default live budget';Repeat=$repeat;Sample=$sample;StartupReadyMs=[math]::Round($startup);FourTabCommandsMs=[math]::Round($openElapsed);PrivateMiB=if($complete){[math]::Round($privateBytes/1MB,2)};SumWorkingSetMiB=if($complete){[math]::Round($workingBytes/1MB,2)};Processes=$count})
    Start-Sleep -Seconds 2
   }
  } finally {if(-not $app.HasExited){[void]$app.CloseMainWindow();if(-not $app.WaitForExit(15000)){Stop-Process -Id $app.Id -Force}}}
  Start-Sleep -Seconds 2
 }
}
$rows | Export-Csv -NoTypeInformation -Encoding utf8 $OutputPath
$rows | Format-Table
Write-Output 'Missing memory totals mean the identified tree could not be fully sampled. PrivateMiB is committed private memory. Summed working sets double-count shared pages. Startup includes a 200ms polling interval. Tab-command elapsed time includes deliberate waits. This is a CI internal-page scenario, not a general browsing benchmark.'
