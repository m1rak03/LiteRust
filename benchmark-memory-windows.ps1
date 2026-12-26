# LiteRust vs Chrome process-tree memory sampling (no synthetic benchmark scores).
# Start both browsers manually, open the same sites, wait for all pages to load.
# Example:
#   .\benchmark-memory-windows.ps1 -LiteRustProcessId 1234 -ChromeProcessId 5678 -Scenario '5-tabs' -Samples 12 -IntervalSeconds 5
# Each row is a point-in-time process TREE sample. The sum of working sets
# double-counts shared pages. PrivateMiB is private committed memory, not resident RAM.
param(
  [Parameter(Mandatory=$true)][ValidateRange(1,2147483647)][int]$LiteRustProcessId,
  [Parameter(Mandatory=$true)][ValidateRange(1,2147483647)][int]$ChromeProcessId,
  [Parameter(Mandatory=$true)][string]$Scenario,
  [ValidateRange(1,100)][int]$Repeat = 1,
  [ValidateRange(2,200)][int]$Samples = 12,
  [ValidateRange(1,3600)][int]$IntervalSeconds = 5,
  [string]$OutputPath = (Join-Path $PSScriptRoot 'memory-samples.csv')
)
$ErrorActionPreference = 'Stop'
if ($LiteRustProcessId -eq $ChromeProcessId) { throw 'Use distinct root process IDs.' }
if (-not (Get-Process -Id $LiteRustProcessId -ErrorAction SilentlyContinue)) { throw 'LiteRust PID not found.' }
if (-not (Get-Process -Id $ChromeProcessId -ErrorAction SilentlyContinue)) { throw 'Chrome PID not found.' }

$rootStarts = @{
  LiteRust = (Get-Process -Id $LiteRustProcessId).StartTime.ToUniversalTime().Ticks
  Chrome = (Get-Process -Id $ChromeProcessId).StartTime.ToUniversalTime().Ticks
}
$previousCpu = @{}
$previousTime = @{}
$clock = [System.Diagnostics.Stopwatch]::StartNew()

function Get-ProcessTree {
  param([int]$RootId, [object[]]$AllProcesses)
  # Use creation times from the same CIM snapshot for every parent/child edge.
  # Windows retains a dead parent's numeric PID, which can already belong to another process.
  $born = @{}
  $rootRow = $AllProcesses | Where-Object ProcessId -eq $RootId
  if ($null -eq $rootRow.CreationDate) { throw 'Root not found in process inventory; discard this run.' }
  $born[$RootId] = $rootRow.CreationDate.ToUniversalTime().Ticks
  $complete = $true
  do {
    $changed = $false
    foreach ($item in $AllProcesses) {
      $parent = [int]$item.ParentProcessId
      $child = [int]$item.ProcessId
      if (!$born.ContainsKey($parent) -or $born.ContainsKey($child)) { continue }
      if ($null -eq $item.CreationDate) { $complete = $false; continue }
      $ticks = $item.CreationDate.ToUniversalTime().Ticks
      if ($ticks -lt $born[$parent]) { continue }
      $born[$child] = $ticks
      $changed = $true
    }
  } while ($changed)
  [pscustomobject]@{ Born = $born; Complete = $complete }
}

function Get-MemorySnapshot {
  param([string]$Browser, [int]$RootId, [int]$Sample, [object[]]$AllProcesses)
  $root = Get-Process -Id $RootId -ErrorAction Stop
  if ($root.StartTime.ToUniversalTime().Ticks -ne $rootStarts[$Browser]) { throw 'Root PID was reused; discard this run.' }
  $timestamp = $clock.Elapsed.TotalSeconds
  $cpu = @{}
  [double]$deltaCpu = 0
  $tree = Get-ProcessTree -RootId $RootId -AllProcesses $AllProcesses
  [long]$privateBytes = 0
  [long]$workingBytes = 0
  $found = 0
  foreach ($childId in $tree.Born.Keys) {
    try {
      $process = Get-Process -Id $childId -ErrorAction Stop
      $ticks = $process.StartTime.ToUniversalTime().Ticks
      # CIM timestamps may lose sub-millisecond precision. Never sample a newer
      # process simply because its PID matches an inventory row.
      if ([math]::Abs($ticks - $tree.Born[$childId]) -ge [TimeSpan]::TicksPerMillisecond) { continue }
      if ($childId -eq $RootId -and $ticks -ne $rootStarts[$Browser]) { continue }
      $identity = "$childId/$ticks"
      $seconds = $process.TotalProcessorTime.TotalSeconds
      $privateSize = $process.PrivateMemorySize64
      $workingSize = $process.WorkingSet64
      if ($null -eq $seconds -or $null -eq $privateSize -or $null -eq $workingSize) { continue }
      $cpu[$identity] = $seconds
      if ($previousCpu.ContainsKey($Browser) -and $previousCpu[$Browser].ContainsKey($identity)) {
        $deltaCpu += [math]::Max(0, $seconds - $previousCpu[$Browser][$identity])
      }
      $privateBytes += [long]$privateSize
      $workingBytes += [long]$workingSize
      $found++
    } catch { } # Exited or inaccessible between inventory and counter reads.
  }
  $cpuPercent = $null
  $complete = $tree.Complete -and $found -eq $tree.Born.Count
  if (!$complete) {
    # A missing member does not have zero memory/CPU. Invalidate the next
    # interval as well: it must start from a complete previous snapshot.
    $previousTime.Remove($Browser)
  } elseif ($previousTime.ContainsKey($Browser)) {
    $elapsed = $timestamp - $previousTime[$Browser]
    $cpuPercent = [math]::Round(100 * $deltaCpu / $elapsed / [Environment]::ProcessorCount, 3)
  }
  $previousCpu[$Browser] = $cpu
  if ($complete) { $previousTime[$Browser] = $timestamp }
  [pscustomobject]@{
    Scenario = $Scenario
    Repeat = $Repeat
    CpuPercent = $cpuPercent
    Timestamp = (Get-Date).ToString('o')
    Sample = $Sample
    Browser = $Browser
    RootPid = $RootId
    Processes = $found
    PrivateMiB = if ($complete) { [math]::Round($privateBytes / 1MB, 2) }
    SumWorkingSetMiB = if ($complete) { [math]::Round($workingBytes / 1MB, 2) }
  }
}

$rows = @()
for ($sample = 1; $sample -le $Samples; $sample++) {
  $allProcesses = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CreationDate)
  $rows += Get-MemorySnapshot -Browser 'LiteRust' -RootId $LiteRustProcessId -Sample $sample -AllProcesses $allProcesses
  $rows += Get-MemorySnapshot -Browser 'Chrome' -RootId $ChromeProcessId -Sample $sample -AllProcesses $allProcesses
  if ($sample -lt $Samples) { Start-Sleep -Seconds $IntervalSeconds }
}
$rows | Export-Csv -Path $OutputPath -NoTypeInformation -Encoding UTF8
Write-Host "Memory samples saved: $OutputPath"
foreach ($browser in @('LiteRust','Chrome')) {
  $sorted = @($rows | Where-Object { $_.Browser -eq $browser -and $null -ne $_.PrivateMiB } | Sort-Object PrivateMiB)
  $n = $sorted.Count
  if (!$n) { Write-Host "$browser median private memory: N/A (no complete samples)"; continue }
  $mid = [int][math]::Floor($n / 2)
  if (($n % 2) -eq 0) {
    $median = ($sorted[$mid - 1].PrivateMiB + $sorted[$mid].PrivateMiB) / 2
  } else { $median = $sorted[$mid].PrivateMiB }
  Write-Host ('{0} median private memory: {1:N2} MiB ({2} samples)' -f $browser,$median,$n)
}
Write-Host 'CPU is machine-normalized and excludes processes absent from either snapshot (underestimates churn). PrivateMiB is committed private bytes, not physical RAM. Repeat each scenario at least three times.'
