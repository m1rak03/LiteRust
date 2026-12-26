param(
    [Parameter(Mandatory=$true)][string]$Baseline,
    [Parameter(Mandatory=$true)][string]$Candidate,
    [string[]]$Additional = @(),
    [ValidateRange(1,10)][int]$Repeats = 3,
    [int[]]$Tabs = @(4,12),
    [switch]$CompareHomeCache
)
$ErrorActionPreference = 'Stop'
$temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [IO.Path]::GetTempPath() }
$temp = (Resolve-Path -LiteralPath $temp).Path
$versions = @(
    @{ Executable = (Resolve-Path -LiteralPath $Baseline).Path; Role = 'baseline' },
    @{ Executable = (Resolve-Path -LiteralPath $Candidate).Path; Role = 'candidate' }
)
for ($i = 0; $i -lt $Additional.Count; $i++) {
    $versions += @{ Role = ('comparison-' + ($i + 1)); Executable = (Resolve-Path -LiteralPath $Additional[$i]).Path }
}


foreach ($tabCount in $Tabs) {
    for ($run = 1; $run -le $Repeats; $run++) {
        $order = @($versions)
        if ($run % 2 -eq 0) { [array]::Reverse($order) }
        foreach ($version in $order) {
            $fixture = (New-Item -ItemType Directory (Join-Path $temp ('literust-tab-load-' + [Guid]::NewGuid().ToString('N')))).FullName
            $info = [Diagnostics.ProcessStartInfo]::new()
            $info.FileName = $version.Executable
            $info.Arguments = '--session-self-test tab-load'
            $info.UseShellExecute = $false
            $info.CreateNoWindow = $true
            $info.RedirectStandardError = $true
            $info.EnvironmentVariables['LOCALAPPDATA'] = $fixture
            $info.EnvironmentVariables['LITERUST_SESSION_TEST_ROOT'] = $fixture
            $info.EnvironmentVariables['LITERUST_BENCHMARK_TABS'] = [string]$tabCount
            if ($CompareHomeCache) {
                $info.EnvironmentVariables['LITERUST_BENCHMARK_HOME_CACHE'] = '1'
            } else {
                $info.EnvironmentVariables.Remove('LITERUST_BENCHMARK_HOME_CACHE')
            }
            $app = [Diagnostics.Process]::Start($info)
            $errors = $app.StandardError.ReadToEndAsync()
            try {
                if (!$app.WaitForExit(50000) -or $app.ExitCode -ne 0) {
                    $reason = if ($app.HasExited) { $errors.GetAwaiter().GetResult() } else { 'Process timeout' }
                    throw ("Could not measure " + $version.Role + " at " + $tabCount + " tabs. " + $reason)
                }
                $file = Join-Path $fixture 'tab-load.json'
                $result = Get-Content -LiteralPath $file -Raw | ConvertFrom-Json
                $expected = $tabCount
                if ($CompareHomeCache -and $version.Role -eq 'candidate') {
                    $expected = [Math]::Min(2, $tabCount)
                }
                # A partial inventory is not a process-tree total. Keep missing
                # measurements null instead of rounding them to a measured zero.
                $complete = !$result.sample.partial_inventory -and $null -ne $result.sample.process_count
                $memoryComplete = $complete -and $result.sample.memory_coverage -eq $result.sample.process_count -and
                    $null -ne $result.sample.private_bytes -and $null -ne $result.sample.working_set_bytes
                $cpuComplete = $complete -and $result.sample.cpu_coverage -eq $result.sample.process_count -and
                    $null -ne $result.sample.cpu_percent
                if ($CompareHomeCache -and !$memoryComplete) {
                    throw "Incomplete process inventory in $($version.Role): $(Get-Content -Raw $file)"
                }
                if ($result.tabs -ne $tabCount -or $result.live_tabs -ne $expected -or !$result.sample.memory_coverage) {
                    throw "Expected $expected live views for $($version.Role) at $tabCount tabs, got $($result.live_tabs)"
                }
                [pscustomobject]@{
                    Role = $version.Role
                    Version = $result.version
                    Runtime = $result.runtime
                    Tabs = $tabCount
                    LiveViews = $result.live_tabs
                    SumWorkingSetMiB = if ($memoryComplete) { [Math]::Round($result.sample.working_set_bytes / 1MB, 1) }
                    Run = $run
                    PrivateMiB = if ($memoryComplete) { [Math]::Round($result.sample.private_bytes / 1MB, 1) }
                    Processes = $result.sample.process_count
                    MemorySampled = $result.sample.memory_coverage
                    CpuPercent = if ($cpuComplete) { [Math]::Round($result.sample.cpu_percent, 3) }
                    CpuSampled = $result.sample.cpu_coverage
                }
            } finally {
                if (!$app.HasExited) {
                    $app.Kill()
                    [void]$app.WaitForExit(10000)
                }
                $app.Dispose()
                $resolved = (Resolve-Path -LiteralPath $fixture).Path
                if ([IO.Path]::GetDirectoryName($resolved) -eq $temp -and
                    [IO.Path]::GetFileName($resolved).StartsWith('literust-tab-load-')) {
                    Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction SilentlyContinue
                }
            }
        }
    }
}
