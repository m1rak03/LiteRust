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
    function New-Object([string]$ComObject) {
        if ($ComObject -ne 'WScript.Shell') { throw "Unexpected object: $ComObject" }
        $keys = [pscustomobject]@{}
        $keys | Add-Member ScriptMethod AppActivate { return $true }
        $keys | Add-Member ScriptMethod SendKeys {}
        $keys
    }
    function Start-Process([string]$FilePath, [string]$ArgumentList, [switch]$PassThru) {
        if ($FilePath -notin @('old-fixture','new-fixture')) { throw "Unexpected executable: $FilePath" }
        $logName = if ($FilePath -eq 'old-fixture') {'startup.log'} else {'private-startup.log'}
        [IO.File]::WriteAllText((Join-Path $diagnostics $logName), 'Main toolbar IPC ready')
        $app = [pscustomobject]@{Id=100; HasExited=$false; StartTime=$epoch.AddSeconds(10); MainWindowHandle=123}
        $app | Add-Member ScriptMethod Refresh {}
        $app | Add-Member ScriptMethod CloseMainWindow {return $true}
        $app | Add-Member ScriptMethod WaitForExit {return $true}
        $app
    }
    function Start-Sleep([int]$Seconds, [int]$Milliseconds) {}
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
    } finally {
        $env:LOCALAPPDATA = $previousLocalAppData
        if (Test-Path -LiteralPath $local) { Remove-Item -LiteralPath $local -Recurse -Force }
    }
    if ($failures) { throw ($failures -join " | ") }
    Write-Output 'PASS: 3 synthetic process inventories in both manual and release CSV paths; ancestry, PID identity, missing vs measured zero and independent controls'
} finally {
    if (Test-Path -LiteralPath $csv) { Remove-Item -LiteralPath $csv }
}
