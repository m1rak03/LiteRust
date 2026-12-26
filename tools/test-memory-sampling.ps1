# Exercise the documented comparison command on synthetic CIM and counter snapshots.
# Never enumerate, measure, launch or stop real processes.
$ErrorActionPreference = 'Stop'
$benchmark = Join-Path (Split-Path -Parent $PSScriptRoot) 'benchmark-memory-windows.ps1'
$csv = Join-Path ([IO.Path]::GetTempPath()) ('literust-memory-fixture-' + [Guid]::NewGuid() + '.csv')
$epoch = [DateTime]::new(2025, 1, 1, 0, 0, 0, [DateTimeKind]::Utc)
function Get-CimInstance([string]$ClassName) {
    if ($ClassName -ne 'Win32_Process') { throw "Unexpected class: $ClassName" }
    # Parent 100 was reused; orphan 104 belongs to a former incarnation.
    # 105 is even younger than 100 but older than its immediate parent, 101.
    foreach ($r in @(@(105,101,12),@(101,100,15),@(104,100,5),@(100,0,10),@(200,0,3))) {
        [pscustomobject]@{ProcessId=$r[0]; ParentProcessId=$r[1]; CreationDate=$epoch.AddSeconds($r[2])}
    }
}
function Get-Process {
    [CmdletBinding()]param([int]$Id)
    $born = @{100=10; 101=15; 104=5; 105=12; 200=3}[$Id]
    $bytes = @{100=1MB; 101=2MB; 104=16MB; 105=32MB; 200=4MB}[$Id]
    if ($Id -eq 101) {
        if ($case -eq 'exited' -and $ErrorActionPreference -eq 'SilentlyContinue') { return }
        if ($case -eq 'exited') { throw 'Synthetic renderer exited between inventory and read' }
        if ($case -eq 'reused') { $born += 60; $bytes=64MB }
    }
    [pscustomobject]@{StartTime=$epoch.AddSeconds($born); PrivateMemorySize64=$bytes
        WorkingSet64=$bytes*2; TotalProcessorTime=[TimeSpan]::Zero}
}
function Start-Sleep([int]$Seconds) { }
try {
    $failures = @()
    foreach ($case in @('complete','exited','reused')) {
        & $benchmark -LiteRustProcessId 100 -ChromeProcessId 200 -Scenario 'fixture' -Repeat 1 -Samples 2 -IntervalSeconds 1 -OutputPath $csv
        $rows = @(Import-Csv -LiteralPath $csv)
        $a = @($rows | Where-Object Browser -eq 'LiteRust')
        $b = @($rows | Where-Object Browser -eq 'Chrome')
        if ($a.Count -ne 2 -or $b.Count -ne 2 -or $b[0].PrivateMiB -ne '4' -or $b[1].CpuPercent -ne '0') {
            $failures += "$case : complete isolated control rows are incorrect"
        }
        if ($case -eq 'complete') {
            if ($a[0].PrivateMiB -ne '3' -or $a[0].SumWorkingSetMiB -ne '6' -or $a[0].Processes -ne '2' -or $a[0].CpuPercent -ne '' -or $a[1].CpuPercent -ne '0') {
                $failures += "complete: expected two processes totaling 3/6 MiB; got $($a[0].Processes) totaling $($a[0].PrivateMiB)/$($a[0].SumWorkingSetMiB)"
            }
        } elseif ($a[0].PrivateMiB -ne '' -or $a[1].SumWorkingSetMiB -ne '' -or $a[1].CpuPercent -ne '') {
            $failures += "$case : partial inventory was promoted to totals: $($a[0].PrivateMiB)/$($a[1].SumWorkingSetMiB) MiB; CPU $($a[1].CpuPercent)"
        }
    }
    # Also exercise the CSV generated during the real installer release workflow,
    # using synthetic browsers, readiness logs and keys in a disposable root.
    $previousLocalAppData = $env:LOCALAPPDATA
    $local = Join-Path ([IO.Path]::GetTempPath()) ('literust-release-memory-' + [Guid]::NewGuid())
    $diagnostics = Join-Path $local 'LiteRustBrowser/diagnostics'
    # A process-owned handle is not necessarily the foreground window; never call user32
    # or send real keystrokes in this fixture. Failure cases cannot produce a result CSV.
    Add-Type -TypeDefinition @'
using System;
public static class LiteRustBenchmarkWindow {
    public static int Foreground, Owner, Requests, AcquireAfter;
    public static IntPtr GetForegroundWindow() { return (IntPtr)Foreground; }
    public static uint OwnerOf(IntPtr h) { return h == (IntPtr)123 ? (uint)Owner : 999u; }
    public static bool SetForegroundWindow(IntPtr h) {
        if (h != (IntPtr)123 || Owner != 100) throw new Exception("Activation of foreign window");
        if (++Requests >= AcquireAfter) Foreground = 123;
        return false; // Not a reliable observation of the foreground, even on a later poll.
    }
}
'@
    $fixture = @{ totalSent=0; sent=0; log=''; mode='complete' }
    function New-Object([string]$ComObject) {
        if ($ComObject -ne 'WScript.Shell') { throw "Unexpected object: $ComObject" }
        $keys = [pscustomobject]@{}
        $keys | Add-Member ScriptMethod AppActivate {
            if ($args[0] -ne 100) { throw 'Activation must target the benchmark PID' }
            if ($fixture.mode -eq 'alternate') { [LiteRustBenchmarkWindow]::Foreground=123; return $false }
            return $true  # In the foreign case, this must never grant permission to send.
        }
        $keys | Add-Member ScriptMethod SendKeys {
            if ($args[0] -cne '^t') { throw 'Unexpected fixture command' }
            $fixture.totalSent++; $fixture.sent++
            if (!(($fixture.mode -eq 'dropped' -and $fixture.sent -eq 2) -or ($fixture.mode -eq 'late-ack' -and $fixture.sent -eq 4))) {
                [IO.File]::AppendAllText($fixture.log, "Shortcut dispatched: new_tab`n")
            }
            if ($fixture.mode -eq 'lost' -and $fixture.sent -eq 2) { [LiteRustBenchmarkWindow]::Foreground=777 }
        }
        $keys
    }
    function Start-Process([string]$FilePath, [string]$ArgumentList, [switch]$PassThru) {
        if ($FilePath -notin @('old-fixture','new-fixture')) { throw "Unexpected executable: $FilePath" }
        $logName = if ($FilePath -eq 'old-fixture') {'startup.log'} else {'private-startup.log'}
        $fixture.log=Join-Path $diagnostics $logName
        [IO.File]::WriteAllText($fixture.log, "Main toolbar IPC ready`n")
        $fixture.sent=0; $fixture.delivered=$false
        [LiteRustBenchmarkWindow]::Requests=0
        [LiteRustBenchmarkWindow]::AcquireAfter=2
        [LiteRustBenchmarkWindow]::Owner=if ($fixture.mode -eq 'stale') {999} else {100}
        [LiteRustBenchmarkWindow]::Foreground=if ($fixture.mode -in @('delayed','foreign','alternate')) {777} else {123}
        if ($fixture.mode -in @('foreign','alternate')) { [LiteRustBenchmarkWindow]::AcquireAfter=[int]::MaxValue }
        $app = [pscustomobject]@{Id=100; HasExited=$false; StartTime=$epoch.AddSeconds(10); MainWindowHandle=123}
        $app | Add-Member ScriptMethod Refresh { if ($fixture.mode -eq 'swapped' -and $fixture.sent -ge 2) { $this.MainWindowHandle=321 } }
        $app | Add-Member ScriptMethod CloseMainWindow {return $true}
        $app | Add-Member ScriptMethod WaitForExit {return $true}
        $app
    }
    function Start-Sleep([int]$Seconds, [int]$Milliseconds) {
        if ($fixture.mode -eq 'late-ack' -and $fixture.sent -eq 4 -and $Milliseconds -eq 100 -and !$fixture.delivered) {
            [IO.File]::AppendAllText($fixture.log, "Shortcut dispatched: new_tab`n")
            $fixture.delivered=$true
        }
    }
    try {
        $env:LOCALAPPDATA = $local
        New-Item -ItemType Directory -Path $diagnostics -Force | Out-Null
        foreach ($case in @('complete','exited','reused')) {
            & (Join-Path $PSScriptRoot 'benchmark-release-windows.ps1') -OldExe old-fixture -NewExe new-fixture -OutputPath $csv | Out-Null
            $rows = @(Import-Csv -LiteralPath $csv)
            if ($rows.Count -ne 18) { $failures += "$case : release benchmark missing rows" }
            foreach ($row in $rows) {
                if ($case -eq 'complete') {
                    if ($row.PrivateMiB -ne '3' -or $row.SumWorkingSetMiB -ne '6') {
                        $failures += "$case : wrong release totals"; break
                    }
                } elseif ($row.PrivateMiB -ne '' -or $row.SumWorkingSetMiB -ne '') {
                    $failures += "$case : release CSV reported partial totals: $($row.PrivateMiB)/$($row.SumWorkingSetMiB)"; break
                }
            }
        }
        foreach ($spec in @(
            @('delayed',24,$null), @('alternate',24,$null), @('foreign',0,'foreground'), @('stale',0,'owner'),
            @('lost',2,'foreground'), @('swapped',2,'owner'), @('dropped',4,'dispatch'), @('late-ack',24,$null)
        )) {
            $fixture.mode=$spec[0]; $fixture.totalSent=0; $errorText=''
            Remove-Item -LiteralPath $csv -ErrorAction SilentlyContinue
            try {
                & (Join-Path $PSScriptRoot 'benchmark-release-windows.ps1') -OldExe old-fixture -NewExe new-fixture -OutputPath $csv | Out-Null
            } catch { $errorText=$_.Exception.Message }
            $expectedError=$spec[2]
            if ($null -eq $expectedError) {
                if ($errorText -or !(Test-Path -LiteralPath $csv) -or @(Import-Csv -LiteralPath $csv).Count -ne 18) {
                    $failures += "$($fixture.mode): valid run did not yield all 18 rows: $errorText"
                }
            } elseif ($errorText -notmatch $expectedError -or (Test-Path -LiteralPath $csv)) {
                $failures += "$($fixture.mode): missing explicit failure, or produced invalid CSV: $errorText"
            }
            if ($fixture.totalSent -ne $spec[1]) {
                $failures += "$($fixture.mode): sent $($fixture.totalSent) commands, expected $($spec[1])"
            }
        }
    } finally {
        $env:LOCALAPPDATA = $previousLocalAppData
        if (Test-Path -LiteralPath $local) { Remove-Item -LiteralPath $local -Recurse -Force }
    }
    if ($failures) { throw ($failures -join " | ") }
    Write-Output 'PASS: bounded foreground acquisition, refused activation, stale owner, changed handle, mid-sample focus loss and lost/delayed dispatch'
    Write-Output 'PASS: 3 synthetic process inventories in both manual and release CSV paths; ancestry, PID identity, missing vs measured zero and independent controls'
} finally {
    if (Test-Path -LiteralPath $csv) { Remove-Item -LiteralPath $csv }
}
