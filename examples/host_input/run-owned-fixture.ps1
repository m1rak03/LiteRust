# Diagnostic only. Run in a disposable interactive Windows session with already
# installed official WebView2, or an externally preverified Fixed Runtime
# disposable hosted fixture, with no other windows receiving test input.
# No downloads, installation, overrides, synthetic input, or system changes.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string] $ProbeExe,
  [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string] $RuntimeExe,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string] $ExpectedRuntimeSHA256,
  [Parameter(Mandatory)][ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$')][string] $RuntimeVersion,
  [string] $FixedRoot,
  [string] $ExpectedCabSHA256,
  [string] $ExpectedManifestSHA256,
  [string] $ExpectedLoaderSHA256
)
$ErrorActionPreference = 'Stop'
$probe = (Get-Item -LiteralPath $ProbeExe).FullName
$fixedParams = @('FixedRoot','ExpectedCabSHA256','ExpectedManifestSHA256','ExpectedLoaderSHA256')
$bound = $PSBoundParameters
$provided = @($fixedParams | Where-Object { $bound.ContainsKey($_) })
$fixed = $provided.Count -gt 0
if ($fixed -and $provided.Count -ne $fixedParams.Count) { throw 'Supply all Fixed preparation values; no fallback.' }
if ($fixed) {
  if ($env:GITHUB_ACTIONS -cne 'true' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or $env:RUNNER_OS -cne 'Windows' -or $env:RUNNER_ARCH -cne 'X64') { throw 'Only disposable hosted Windows x64 may select Fixed Runtime.' }
  # Reject unsafe names before querying payload paths. Native admission checks
  # the same dedicated scope plus canonical identity and every member.
  $temp = $env:RUNNER_TEMP
  if ($temp -cnotmatch '^[A-Za-z]:\\[A-Za-z0-9 ._+\\-]+$' -or
      $temp -match '\\(Windows|Program Files(?: \(x86\))?|ProgramData|Edge|EdgeWebView|Application)(?:\\|$)' -or
      $FixedRoot -cnotmatch ('^' + [regex]::Escape($temp) + '\\literust-host-input-fixed-[0-9a-f]{32}$')) { throw 'Expected dedicated Fixed fixture directly under safe RUNNER_TEMP.' }
  foreach ($component in $temp.Substring(3).Split([char[]]@([char]92), [System.StringSplitOptions]::None)) {
    if (-not $component -or $component -in @('.','..') -or $component.EndsWith('.') -or $component.EndsWith(' ') -or
        $component -match '^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(?:\.|$)') { throw 'Ambiguous RUNNER_TEMP path.' }
  }
  $expectedImage = Join-Path $FixedRoot 'runtime\msedgewebview2.exe'
  if ($RuntimeExe -ine $expectedImage) { throw 'RuntimeExe is not the exact Fixed image.' }
  function Assert-PlainFilePath([string] $path) {
    $p=$path
    $first=$true
    while ($p) {
      $item=Get-Item -LiteralPath $p -ErrorAction Stop
      if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0 -or ($first -and $item.PSIsContainer)) { throw 'Nonregular prepared file or reparse point.' }
      $first=$false
      $p=[IO.Path]::GetDirectoryName($p)
    }
  }
  Assert-PlainFilePath $expectedImage
  foreach ($value in @($ExpectedCabSHA256,$ExpectedManifestSHA256,$ExpectedLoaderSHA256)) {
    if ($value -cnotmatch '^[0-9a-fA-F]{64}$') { throw 'Externally approved Fixed SHA256 values are mandatory.' }
  }
  $ExpectedCabSHA256=$ExpectedCabSHA256.ToLowerInvariant()
  $ExpectedManifestSHA256=$ExpectedManifestSHA256.ToLowerInvariant()
  $ExpectedLoaderSHA256=$ExpectedLoaderSHA256.ToLowerInvariant()
  $cab=Join-Path $FixedRoot 'payload.cab'
  $manifest=Join-Path $FixedRoot 'runtime.manifest'
  $loader=Join-Path (Split-Path -Parent $probe) 'WebView2Loader.dll'
  foreach ($path in @($cab,$manifest,$loader)) { Assert-PlainFilePath $path }
}
$runtime = (Get-Item -LiteralPath $RuntimeExe).FullName
if ([version]$RuntimeVersion -lt [version]'138.0.3351.48') { throw 'Unsupported runtime: no fallback.' }
if ((Split-Path -Leaf $runtime) -ine 'msedgewebview2.exe') { throw 'Expected the actual WebView2 runtime executable.' }
if (Get-ChildItem Env: | Where-Object { $_.Name -like 'WEBVIEW2_*' -or ($fixed -and $_.Name -like 'COREWEBVIEW2_*') }) { throw 'Runtime environment override present.' }
function Assert-MicrosoftSignature([string] $path) {
  $sig = Get-AuthenticodeSignature -LiteralPath $path
  if ($sig.Status -ne 'Valid' -or $null -eq $sig.SignerCertificate -or
      $sig.SignerCertificate.GetNameInfo([System.Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false) -ne 'Microsoft Corporation') {
    throw 'Runtime signer is not verified by Windows Authenticode policy as Microsoft Corporation.'
  }
}
function Assert-VerifiedRuntime {
  Assert-MicrosoftSignature $runtime
  if ((Get-FileHash -LiteralPath $runtime -Algorithm SHA256).Hash -ine $ExpectedRuntimeSHA256) { throw 'Runtime executable digest mismatch.' }
  if ((Get-Item -LiteralPath $runtime).VersionInfo.ProductVersion -cne $RuntimeVersion) { throw 'Runtime executable version mismatch.' }
  if ($fixed) {
    Assert-MicrosoftSignature $cab
    foreach ($item in @(@{Path=$cab;Sha=$ExpectedCabSHA256},@{Path=$manifest;Sha=$ExpectedManifestSHA256},@{Path=$loader;Sha=$ExpectedLoaderSHA256})) {
      if ((Get-FileHash -LiteralPath $item.Path -Algorithm SHA256).Hash -ine $item.Sha) { throw 'Fixed preparation or pinned loader checksum mismatch.' }
    }
  }
}
Assert-VerifiedRuntime
$probeHash = (Get-FileHash -LiteralPath $probe -Algorithm SHA256).Hash
Write-Output (@{ diagnostic = 'standalone'; os = [Environment]::OSVersion.VersionString; runtime = $RuntimeVersion; runtime_sha256 = $ExpectedRuntimeSHA256; probe_sha256 = $probeHash; physical_hid_proven = $false; runtime_selection = $(if ($fixed) {'fixed-preprepared'} else {'installed'}) } | ConvertTo-Json -Compress)
# Capture only bounded stdout of our own diagnostic EXE, while streaming
# complete lines to the attended operator. Compare exact DPI receipts before
# displaying B stage instructions. No input dispatch or desktop control here.
$logParent = if ($fixed) { $FixedRoot } else { [IO.Path]::GetTempPath() }
$logRoot = Join-Path $logParent ('literust-host-input-dpi-comparison-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $logRoot | Out-Null
$baselineDpiReceipt = $null
function Read-CompleteFixtureLines([string] $path, [bool] $finished) {
  if (-not (Test-Path -LiteralPath $path)) {
    if ($finished) { throw 'Fixture output absent.' }
    return
  }
  $stream = [IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
  try {
    if ($stream.Length -gt 65536) { throw 'Fixture stdout exceeded diagnostic bound.' }
    $buffer = [byte[]]::new([int]$stream.Length)
    $n = 0
    while ($n -lt $buffer.Length) {
      $k = $stream.Read($buffer,$n,$buffer.Length-$n)
      if ($k -le 0) { break }
      $n += $k
    }
    $last = -1
    for ($i=$n-1; $i -ge 0; $i--) { if ($buffer[$i] -eq 10) { $last=$i; break } }
    if ($finished -and $last -ne $n-1) { throw 'Incomplete fixture stdout line.' }
    if ($last -ge 0) {
      $text = [Text.UTF8Encoding]::new($false,$true).GetString($buffer,0,$last+1)
      $lines = $text.Substring(0,$text.Length-1).Split([char]10)
      foreach ($line in $lines) { Write-Output ($line.TrimEnd([char]13)) }
    }
  } finally { $stream.Dispose() }
}
foreach ($mode in @('A','B')) {
  Assert-VerifiedRuntime
  if ((Get-FileHash -LiteralPath $probe -Algorithm SHA256).Hash -ne $probeHash) { throw 'Probe binary changed during A/B.' }
  # Explicit owned window fixture, no programmatic input. Every process has an independent UDF.
  if ($fixed) {
    $exeSha = $ExpectedRuntimeSHA256.ToLowerInvariant()
    $argLine = "--synthetic-own-windows-fixed $mode $RuntimeVersion `"$FixedRoot`" $ExpectedCabSHA256 $ExpectedManifestSHA256 $exeSha"
  } else {
    $argLine = "--synthetic-own-windows $mode $RuntimeVersion `"$runtime`""
  }
  $stdout = Join-Path $logRoot "$mode.stdout.jsonl"
  $stderr = Join-Path $logRoot "$mode.stderr.log"
  $process = Start-Process -FilePath $probe -ArgumentList $argLine -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
  $clock = [Diagnostics.Stopwatch]::StartNew()
  $seen = 0
  $modeReceipt = $null
  $finishedWitness = 0
  try {
    while ($true) {
      $exited = $process.WaitForExit(100)
      $lines = @(Read-CompleteFixtureLines $stdout $exited)
      if ($lines.Count -lt $seen) { throw 'Fixture stdout changed or truncated.' }
      for ($i=$seen; $i -lt $lines.Count; $i++) {
        $line=$lines[$i]
        if ($line.StartsWith('{"dpi_admission":')) {
          if ($null -ne $modeReceipt) { throw 'Duplicate DPI admission receipt.' }
          $e=($line | ConvertFrom-Json).dpi_admission
          if ($e.context -cne 'per-monitor-v2' -or $e.bounds_mode -cne 'raw_pixels' -or
              $e.dpi.Count -ne 4 -or $e.rects.Count -ne 4 -or $e.css.Count -ne 2) { throw 'Missing DPI geometry witness.' }
          $modeReceipt=$line
          if ($mode -eq 'B' -and $modeReceipt -cne $baselineDpiReceipt) {
            # Abort our own B process before relaying any B-stage instructions.
            throw 'A/B exact DPI, rectangle or CSS geometry differs; no comparison.'
          }
        }
        if ($line.StartsWith('{"stage":') -or $line -match '"stage":') {
          if ($null -eq $modeReceipt) { throw 'Stage without admitted DPI witness.' }
        }
        if ($line -match '"dpi_witness_revalidated":true') {
          $finished = $line | ConvertFrom-Json
          if ($finished.mode -cne $mode -or $finished.fixture_only -ne $true -or
              $finished.native_default_causality_proven -ne $false -or $finished.physical_hid_proven -ne $false) {
            throw 'Invalid final diagnostic DPI witness.'
          }
          $finishedWitness++
        }
        Write-Output $line
      }
      $seen=$lines.Count
      if ($exited) { break }
      if ($clock.ElapsedMilliseconds -ge 180000) { throw "Mode $mode timed out; stop, no fallback." }
    }
    if ($process.ExitCode -ne 0 -or $null -eq $modeReceipt -or $finishedWitness -ne 1) {
      throw "Mode $mode incomplete; stop, no fallback."
    }
    if ($mode -eq 'A') { $baselineDpiReceipt=$modeReceipt }
  } finally {
    # Stop only the exact diagnostic process object we created, never other WebViews.
    if (-not $process.HasExited) {
      $process.Kill()
      $null=$process.WaitForExit(5000)
    }
    $process.Dispose()
  }
}
Assert-VerifiedRuntime
Write-Output '{"comparison_ran":true,"dpi_geometry_equal":true,"physical_hid_proven":false,"native_default_causality_proven":false,"product_feature_ready":false}'
