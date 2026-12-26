param([Parameter(Mandatory=$true)][string]$Exe)
$ErrorActionPreference='Stop'
$reportRoot=Join-Path $env:LOCALAPPDATA 'LiteRustSessionTest'
$fixture=Join-Path $env:RUNNER_TEMP ('literust-session-fixture-'+[Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $fixture | Out-Null
$helper=Join-Path $PSScriptRoot 'session-fixture.py'
$nonce=[Guid]::NewGuid().ToString('N')
$previousTestRoot=$env:LITERUST_SESSION_TEST_ROOT
$previousTestPort=$env:LITERUST_SESSION_TEST_PORT
$previousTestNonce=$env:LITERUST_SESSION_TEST_NONCE
$env:LITERUST_SESSION_TEST_ROOT=Join-Path $fixture 'storage'
$server=$null
try {
  $server=Start-Process python -ArgumentList '-u',('"' + $helper + '"'),'serve',('"' + $fixture + '"'),$nonce -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $fixture 'http.log') -RedirectStandardError (Join-Path $fixture 'http-error.log')
  # Ready only when the server has bound its own OS-selected port and answers our nonce.
  $port=& python -u $helper 'ready' $fixture $nonce
  if ($LASTEXITCODE -ne 0 -or $server.HasExited -or $port -notmatch '^[0-9]{1,5}$' -or [int]$port -lt 1 -or [int]$port -gt 65535) {
    throw 'Session fixture did not become ready'
  }
  $env:LITERUST_SESSION_TEST_PORT=[string]$port
  $env:LITERUST_SESSION_TEST_NONCE=$nonce
  $index=0
  foreach($phase in @('write-a','read-a','empty-b','write-b','read-b','empty-private','write-private','empty-private','read-a','read-b')) {
    $index++
    $test=Start-Process $Exe -ArgumentList '--session-self-test',$phase -WindowStyle Hidden -PassThru -RedirectStandardError (Join-Path $fixture ('phase-{0:d2}.err.log' -f $index))
    try {
      if(-not $test.WaitForExit(45000)){$test.Kill();[void]$test.WaitForExit(5000);throw "Storage phase timed out: $phase"}
      $test.Refresh()
      if($test.ExitCode -ne 0){throw "Storage phase failed: $phase (exit $($test.ExitCode))"}
      if($server.HasExited){throw "Storage fixture exited during: $phase"}
    } finally {
      $test.Dispose()
    }
    Start-Sleep -Seconds 2
  }
  New-Item -ItemType Directory -Force $reportRoot | Out-Null
  Copy-Item (Join-Path $env:LITERUST_SESSION_TEST_ROOT 'results.log') (Join-Path $reportRoot 'results.log')
  Get-Content (Join-Path $reportRoot 'results.log')
} catch {
  # These files contain only the generated CI fixture and synthetic data.
  foreach($path in @((Join-Path $fixture 'http.log'),(Join-Path $fixture 'http-error.log'),(Join-Path $env:LITERUST_SESSION_TEST_ROOT 'results.log')) + @(Get-ChildItem -LiteralPath $fixture -Filter 'phase-*.err.log' -File | ForEach-Object FullName)) {
    if(Test-Path -LiteralPath $path) {
      Write-Host "Storage fixture diagnostic: $([IO.Path]::GetFileName($path))"
      Get-Content -LiteralPath $path -Tail 100 | Write-Host
    }
  }
  throw
} finally {
  $env:LITERUST_SESSION_TEST_ROOT=$previousTestRoot
  $env:LITERUST_SESSION_TEST_PORT=$previousTestPort
  $env:LITERUST_SESSION_TEST_NONCE=$previousTestNonce
  if($null -ne $server) {
    if(-not $server.HasExited){
      $server.Kill()
      if(-not $server.WaitForExit(5000)){throw "Storage fixture did not shut down"}
    }
    $server.Dispose()
  }
}
