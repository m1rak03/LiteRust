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
    if ($case -eq 'wide' -and $Id -eq 101) { $bytes=1431.75MB }
    if ($case -eq 'zero') { $bytes=0 }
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
using System.IO;
public static class LiteRustBenchmarkWindow {
    public static int Foreground, Owner, Requests, AcquireAfter, Focus, Sent, TotalSent, Observations, Stable;
    public static string Mode, LogPath;
    public static IntPtr GetForegroundWindow() { return (IntPtr)Foreground; }
    public static uint OwnerOf(IntPtr h) { return h == (IntPtr)123 ? (uint)Owner : 999u; }
    // Simulates the independently qualified native candidates, not .NET's
    // first visible main-window guess. No host UI APIs are called.
    public static IntPtr[] FindBrowserWindows(uint pid, string[] titles) {
        if (pid != 100) throw new Exception("Wrong process enumeration");
        bool baseline=LogPath.EndsWith("startup.log", StringComparison.Ordinal)
            && !LogPath.EndsWith("private-startup.log", StringComparison.Ordinal);
        if (baseline ? !(titles.Length == 1 && titles[0] == "LiteRust 0.16-alpha.2 — приватное окно")
            : !(titles.Length == 2 && titles[0] == "LiteRust — приватное окно" && titles[1] == "LiteRust — private window"))
            throw new Exception("Unexpected exact expected private titles");
        Observations++;
        if (Owner != 100 || Mode == "missing-native" || (Mode == "vanished" && Sent >= 2))
            return Array.Empty<IntPtr>();
        if (Mode == "ambiguous" || (Mode == "late-ambiguous" && Sent >= 2))
            return new[] { (IntPtr)123, (IntPtr)321 };
        if (Mode == "unstable") return new[] { (IntPtr)(Observations % 2 == 0 ? 123 : 321) };
        if (Mode == "swapped" && Sent >= 2) return new[] { (IntPtr)321 };
        if (Mode == "settling") {
            if (Observations == 1) return Array.Empty<IntPtr>();
            if (Observations == 2) return new[] { (IntPtr)123, (IntPtr)321 };
            if (Observations == 3) return new[] { (IntPtr)321 };
        }
        Stable++;
        return new[] { (IntPtr)123 };
    }
    public static bool SetForegroundWindow(IntPtr h) {
        if (h != (IntPtr)123 || Owner != 100) throw new Exception("Activation of foreign window");
        if (Mode == "settling" && Stable < 5) throw new Exception("Activation before stable native identity");
        if (++Requests >= AcquireAfter) Foreground = 123;
        return false;
    }
    public static IntPtr FocusedChild(IntPtr h) {
        return h == (IntPtr)123 && Foreground == 123 && Focus == 456
            ? (IntPtr)456 : IntPtr.Zero;
    }
    public static void SendNewTab(IntPtr h, uint pid, string[] titles) {
        if (h != (IntPtr)123 || pid != 100 || Owner != 100 || FocusedChild(h) == IntPtr.Zero || (Mode == "settling" && Stable < 5))
            throw new Exception("Unsafe fixture input");
        var matches=FindBrowserWindows(pid,titles);
        if (matches.Length != 1 || matches[0] != h) throw new Exception("Unsafe native identity before fixture input");
        Sent++; TotalSent++;
        if (Mode == "partial") throw new Exception("incomplete input");
        if (!((Mode == "dropped" || Mode == "late-ack") && Sent == 2)) {
            File.AppendAllText(LogPath, "Shortcut dispatched: new_tab\n");
            if (Mode == "duplicate")
                File.AppendAllText(LogPath, "Shortcut dispatched: new_tab\n");
            if (Mode != "missing-doc" && !(Mode == "stale-doc" && Sent == 2)) {
                File.AppendAllText(LogPath, "New tab document ready\n");
                if (Mode == "stale-doc" && Sent == 1)
                    File.AppendAllText(LogPath, "New tab document ready\n");
            }
        }
        if (Mode == "lost" && Sent == 2) Foreground=777;
        if (Mode == "child-lost" && Sent == 2) Focus=777;
    }
}
'@
    $fixture = @{ log=''; mode='complete'; lockedAttempts=0; oldLog=(Join-Path $diagnostics 'startup.log'); roots=[Collections.Generic.HashSet[string]]::new(); delivered=$false }
    function New-Object([string]$ComObject) {
        if ($ComObject -ne 'WScript.Shell') { throw "Unexpected object: $ComObject" }
        $keys = [pscustomobject]@{}
        $keys | Add-Member ScriptMethod AppActivate {
            if ($args[0] -ne 100) { throw 'Activation must target the benchmark PID' }
            if ($fixture.mode -eq 'alternate') { [LiteRustBenchmarkWindow]::Foreground=123; return $false }
            return $true
        }
        $keys | Add-Member ScriptMethod SendKeys { throw 'legacy COM SendKeys must not be used' }
        $keys
    }
    function Start-Process([string]$FilePath, [string]$ArgumentList, [switch]$PassThru, [hashtable]$Environment) {
        if ($FilePath -notin @('old-fixture','old-modern-fixture','new-fixture')) { throw "Unexpected executable: $FilePath" }
        if ($ArgumentList -ne '--profile main --private --vpn-off' -or !$Environment.LOCALAPPDATA -or $Environment.LOCALAPPDATA -eq $env:LOCALAPPDATA) {
            throw 'run lacks a private isolated fixture profile'
        }
        $root=$Environment.LOCALAPPDATA
        if (!$fixture.roots.Add($root) -or !(Test-Path -LiteralPath $root -PathType Container)) {
            throw 'run profile reused or missing'
        }
        $logName = if ($FilePath -eq 'old-fixture') {'startup.log'} else {'private-startup.log'}
        $diag = Join-Path $root 'LiteRustBrowser/diagnostics'
        New-Item -ItemType Directory -Path $diag -Force | Out-Null
        $fixture.log=Join-Path $diag $logName
        [IO.File]::WriteAllText($fixture.log, "Main toolbar IPC ready`n")
        if ($fixture.mode -ne 'missing-first-doc') { [IO.File]::AppendAllText($fixture.log, "New tab document ready`n") }
        $fixture.delivered=$false; $fixture.lockedAttempts=0
        [LiteRustBenchmarkWindow]::Sent=0
        [LiteRustBenchmarkWindow]::Mode=$fixture.mode
        [LiteRustBenchmarkWindow]::LogPath=$fixture.log
        [LiteRustBenchmarkWindow]::Requests=0
        [LiteRustBenchmarkWindow]::Observations=0
        [LiteRustBenchmarkWindow]::Stable=0
        [LiteRustBenchmarkWindow]::AcquireAfter=2
        [LiteRustBenchmarkWindow]::Owner=if ($fixture.mode -eq 'stale') {999} else {100}
        [LiteRustBenchmarkWindow]::Foreground=if ($fixture.mode -in @('delayed','foreign','alternate','settling')) {777} else {123}
        [LiteRustBenchmarkWindow]::Focus=if ($fixture.mode -in @('late-child','no-child')) {777} else {456}
        if ($fixture.mode -in @('foreign','alternate')) { [LiteRustBenchmarkWindow]::AcquireAfter=[int]::MaxValue }
        $app = [pscustomobject]@{Id=100; HasExited=$false; StartTime=$epoch.AddSeconds(10); MainWindowHandle=123; Refreshes=0}
        $app | Add-Member ScriptMethod Refresh {
            $this.Refreshes++
            if ($fixture.mode -eq 'swapped' -and [LiteRustBenchmarkWindow]::Sent -ge 2) { $this.MainWindowHandle=321 }
            if ($fixture.mode -eq 'dotnet-zero' -and $this.Refreshes -ge 2) { $this.MainWindowHandle=0 }
            if ($fixture.mode -eq 'dotnet-helper' -and $this.Refreshes -ge 2) { $this.MainWindowHandle=321 }
            if ($fixture.mode -eq 'dotnet-noise-after' -and [LiteRustBenchmarkWindow]::Sent -ge 2) { $this.MainWindowHandle=321 }
        }
        $app | Add-Member ScriptMethod CloseMainWindow {return $true}
        $app | Add-Member ScriptMethod WaitForExit {$this.HasExited=$true;return $true}
        $app | Add-Member ScriptMethod Dispose {}
        $app
    }
    function Remove-Item {
        [CmdletBinding()]param([string]$LiteralPath,[switch]$Recurse,[switch]$Force)
        # A renderer can release a handle shortly after its parent has exited.
        # Inject a transient failure only for this test's actual generated root.
        if ($fixture.mode -eq 'cleanup-lock' -and $fixture.roots.Contains($LiteralPath) -and $fixture.lockedAttempts++ -eq 0) {
            throw 'synthetic transient file lock'
        }
        Microsoft.PowerShell.Management\Remove-Item -LiteralPath $LiteralPath -Recurse:$Recurse -Force:$Force
    }
    function Start-Sleep([int]$Seconds, [int]$Milliseconds) {
        if ($fixture.mode -eq 'late-ack' -and [LiteRustBenchmarkWindow]::Sent -eq 2 -and $Milliseconds -eq 100 -and !$fixture.delivered) {
            [IO.File]::AppendAllText($fixture.log, "Shortcut dispatched: new_tab`nNew tab document ready`n")
            $fixture.delivered=$true
        }
        if ($fixture.mode -eq 'late-child' -and $Milliseconds -eq 100) { [LiteRustBenchmarkWindow]::Focus=456 }
    }
    try {
        $env:LOCALAPPDATA = $local
        New-Item -ItemType Directory -Path $diagnostics -Force | Out-Null
        [IO.File]::WriteAllText($fixture.oldLog,'do not read or remove existing profile')
        foreach ($case in @('complete','exited','reused','wide','zero')) {
            $previousCulture=[Globalization.CultureInfo]::CurrentCulture
            try {
                if ($case -eq 'wide') { [Globalization.CultureInfo]::CurrentCulture='ru-RU' }
                $requestedCulture=[Globalization.CultureInfo]::CurrentCulture.Name
                $output=@(& (Join-Path $PSScriptRoot 'benchmark-release-windows.ps1') -OldExe old-fixture -NewExe new-fixture -OutputPath $csv)
                if ([Globalization.CultureInfo]::CurrentCulture.Name -ne $requestedCulture) { $failures += "$case : caller culture changed" }
            } finally { [Globalization.CultureInfo]::CurrentCulture=$previousCulture }
            $rows = @(Import-Csv -LiteralPath $csv)
            if ($rows.Count -ne 18) { $failures += "$case : release benchmark missing rows" }
            $schema='Version,Scenario,Repeat,Sample,StartupReadyMs,FourTabCommandsMs,PrivateMiB,SumWorkingSetMiB,Processes'
            if ($rows.Count -gt 0 -and ($rows[0].PSObject.Properties.Name -join ',') -cne $schema) {
                $failures += "$case : release CSV column contract changed"
            }
            # No terminal-width-sensitive formatting or fabricated zero for incomplete reads.
            $logRows=@($output | Where-Object { $_ -is [string] -and $_.StartsWith('Benchmark row: ') } |
                ForEach-Object { ConvertFrom-Json -InputObject $_.Substring('Benchmark row: '.Length) })
            if ($logRows.Count -ne 18) { $failures += "$case : missing 18 full console rows" }
            $expected=@{complete=@(3,6); wide=@(1432.75,2865.5); zero=@(0,0)}[$case]
            for ($i=0;$i -lt $rows.Count;$i++) {
                $row=$rows[$i]
                if ($null -ne $expected) {
                    if ($row.PrivateMiB -eq '' -or $row.SumWorkingSetMiB -eq '' -or
                        [double]$row.PrivateMiB -ne $expected[0] -or [double]$row.SumWorkingSetMiB -ne $expected[1]) {
                        $failures += "$case : wrong release totals"; break
                    }
                } elseif ($row.PrivateMiB -ne '' -or $row.SumWorkingSetMiB -ne '') {
                    $failures += "$case : release CSV reported partial totals"; break
                }
                if ($i -ge $logRows.Count) { continue }
                $line=$logRows[$i]
                if (($line.PSObject.Properties.Name -join ',') -cne ($row.PSObject.Properties.Name -join ',')) {
                    $failures += "$case : console row schema diverged from CSV"; break
                }
                foreach ($field in $row.PSObject.Properties.Name) {
                    if ($row.$field -ceq '') {
                        if ($null -ne $line.$field) { $failures += "$case : missing $field should be JSON null" }
                    } elseif ($null -eq $line.$field -or [string]$line.$field -cne $row.$field) {
                        $failures += "$case : console row $i field $field differs from CSV"
                    }
                }
            }
        }
        foreach ($spec in @(
            @('delayed',24,$null), @('alternate',24,$null), @('foreign',0,'foreground'), @('stale',0,'owner'),
            @('lost',2,'foreground'), @('swapped',2,'owner'), @('dropped',2,'dispatch'), @('late-ack',24,$null),
            @('no-child',0,'child focus'), @('late-child',24,$null), @('child-lost',2,'child focus'),
            @('partial',1,'incomplete input'), @('missing-doc',1,'document'), @('duplicate',1,'dispatch'),
            @('missing-first-doc',0,'first document'), @('stale-doc',2,'document'), @('cleanup-lock',24,$null),
            @('dotnet-zero',24,$null), @('dotnet-helper',24,$null), @('dotnet-noise-after',24,$null),
            @('settling',24,$null), @('missing-native',0,'window'), @('ambiguous',0,'window'), @('unstable',0,'window'),
            @('vanished',2,'window'), @('late-ambiguous',2,'window')
        )) {
            $fixture.mode=$spec[0]; [LiteRustBenchmarkWindow]::TotalSent=0; $errorText=''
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
            if ([LiteRustBenchmarkWindow]::TotalSent -ne $spec[1]) {
                $failures += "$($fixture.mode): sent $([LiteRustBenchmarkWindow]::TotalSent) commands, expected $($spec[1])"
            }
        }
        # Use a complete process inventory for contract-focused scenarios.
        $case='complete'
        # Compare an independently modelled modern stable release and the
        # unchanged historical binary. The synthetic executables decide which
        # log exists; the benchmark is not allowed to discover/fallback to it.
        foreach ($spec in @(
            @{Name='modern stable'; Exe='old-modern-fixture'; Options=@{OldBaselineContract='modern'}; Mode='complete'; Sent=24; Error=$null},
            @{Name='explicit legacy'; Exe='old-fixture'; Options=@{OldBaselineContract='legacy'}; Mode='complete'; Sent=24; Error=$null},
            @{Name='modern stable with default legacy'; Exe='old-modern-fixture'; Options=@{}; Mode='complete'; Sent=0; Error='startup timed out'},
            @{Name='legacy with modern contract'; Exe='old-fixture'; Options=@{OldBaselineContract='modern'}; Mode='complete'; Sent=0; Error='startup timed out'},
            @{Name='invalid contract'; Exe='old-fixture'; Options=@{OldBaselineContract='auto'}; Mode='complete'; Sent=0; Error='OldBaselineContract'},
            @{Name='modern stable loses foreground'; Exe='old-modern-fixture'; Options=@{OldBaselineContract='modern'}; Mode='lost'; Sent=2; Error='foreground'}
        )) {
            $fixture.mode=$spec.Mode; [LiteRustBenchmarkWindow]::TotalSent=0; $errorText=''
            $rootCount=$fixture.roots.Count
            $contractOptions=$spec.Options
            Remove-Item -LiteralPath $csv -ErrorAction SilentlyContinue
            try {
                & (Join-Path $PSScriptRoot 'benchmark-release-windows.ps1') -OldExe $spec.Exe -NewExe new-fixture -OldVersion 'stable-fixture' -NewVersion 'candidate-fixture' -OutputPath $csv @contractOptions | Out-Null
            } catch { $errorText=$_.Exception.Message }
            if ($null -eq $spec.Error) {
                if ($errorText -or !(Test-Path -LiteralPath $csv)) {
                    $failures += "$($spec.Name): valid baseline contract failed: $errorText"
                } else {
                    $rows=@(Import-Csv -LiteralPath $csv)
                    if ($rows.Count -ne 18 -or
                        @($rows | Where-Object Version -ceq 'stable-fixture').Count -ne 9 -or
                        @($rows | Where-Object Version -ceq 'candidate-fixture').Count -ne 9 -or
                        @($rows | Where-Object { $_.PrivateMiB -ne '3' -or $_.SumWorkingSetMiB -ne '6' }).Count -ne 0) {
                        $failures += "$($spec.Name): missing or invalid 18 measured rows"
                    }
                }
            } elseif ($errorText -notmatch $spec.Error -or (Test-Path -LiteralPath $csv)) {
                $failures += "$($spec.Name): incorrect contract/focus was not rejected: $errorText"
            }
            if ([LiteRustBenchmarkWindow]::TotalSent -ne $spec.Sent) {
                $failures += "$($spec.Name): sent $([LiteRustBenchmarkWindow]::TotalSent) commands, expected $($spec.Sent)"
            }
            if ($spec.Name -eq 'invalid contract' -and $fixture.roots.Count -ne $rootCount) {
                $failures += 'Invalid contract launched a fixture instead of failing parameter validation'
            }
        }
        if ([IO.File]::ReadAllText($fixture.oldLog) -cne 'do not read or remove existing profile') { $failures += 'original profile log changed' }
        foreach ($root in $fixture.roots) { if (Test-Path -LiteralPath $root) { $failures += 'fixture profile not removed after process exit' } }
    } finally {
        $env:LOCALAPPDATA = $previousLocalAppData
        if (Test-Path -LiteralPath $local) { Remove-Item -LiteralPath $local -Recurse -Force }
    }
    if ($failures) { throw ($failures -join " | ") }
    Write-Output 'PASS: isolated profiles, stable unique owned native window, transient .NET mismatch, bounded foreground and child focus, native input count, per-command dispatch and document readiness'
    Write-Output 'PASS: 3 manual and 5 release synthetic process inventories; console/CSV parity for all 18 rows, full multi-digit totals, null vs measured zero, ancestry and PID identity'
} finally {
    if (Test-Path -LiteralPath $csv) { Remove-Item -LiteralPath $csv }
}
