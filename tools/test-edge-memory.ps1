Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$tokens=$null; $errors=$null
$ast=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot "benchmark-edge-memory.ps1"),[ref]$tokens,[ref]$errors)
if($errors.Count){throw "$errors"}
$defs=@($ast.FindAll({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -in @('Get-Inventory','Get-TreeKey','Read-Sample','Read-SharedText')},$true))
foreach($d in $defs){. ([scriptblock]::Create($d.Extent.Text))}
$proc=[Diagnostics.Process]::GetCurrentProcess()
$mode='healthy'; $global:n=0
function Get-CimInstance($Type,[string[]]$Property){
 $r=$proc.Id; $birth=$proc.StartTime; $c=$r+100000;$g=$c+1
 if($Type -eq 'Win32_Process'){
  $global:n++
  [pscustomobject]@{ProcessId=$r;ParentProcessId=$r-1;Name='literust-browser.exe';CreationDate=$birth}
  [pscustomobject]@{ProcessId=$c;ParentProcessId=$r;Name='msedgewebview2.exe';CreationDate=$birth.AddSeconds(1)}
  if($mode -ne 'race' -or $global:n%2 -eq 1){
   [pscustomobject]@{ProcessId=$g;ParentProcessId=$c;Name='msedgewebview2.exe';CreationDate=$birth.AddSeconds(2)}
  }
  [pscustomobject]@{ProcessId=$g+1;ParentProcessId=0;Name='msedge.exe';CreationDate=$birth.AddDays(-1)}
  [pscustomobject]@{ProcessId=$g+2;ParentProcessId=$r;Name='msedge.exe';CreationDate=$birth.AddDays(-3)}
 } else {
  foreach($id in @($r,$c,$g,$($g+1),$($g+2))){
   if ($mode -eq 'missing' -and $id -eq $c){continue}
   [pscustomobject]@{IDProcess=$id;WorkingSetPrivate=123;PrivateBytes=456}
  }
  if ($mode -eq 'duplicate'){[pscustomobject]@{IDProcess=$r;WorkingSetPrivate=1;PrivateBytes=1}}
 }
}
$sample=Read-Sample $proc 'msedgewebview2.exe'
if($sample.processCount -ne 3 -or $sample.privateCommitBytes -ne 1368 -or $sample.privateWorkingSetBytes -ne 369){throw ($sample|ConvertTo-Json)}
foreach($bad in 'missing','duplicate','race'){
 $mode=$bad;$global:n=0;$failed=$false
 try{[void](Read-Sample $proc 'msedgewebview2.exe')}catch{$failed=$true;"Reject: $_"}
 if(!$failed){throw "Accepted $bad"}
}
"PASS: working-set and commit totals, unrelated/stale PID exclusion, missing/duplicate/churn fail closed"

# Reproduce the live Windows writer sharing contract in a unique synthetic file.
$logPath=Join-Path ([IO.Path]::GetTempPath()) ('literust-edge-log-' + [guid]::NewGuid().ToString('N') + '.txt')
$writer=[IO.File]::Open($logPath,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::Read)
try {
 $expected="LiteRust 0.22.2-alpha.5 startup`nWebView2 Runtime available: 158.0.4370.61`n"
 $bytes=[Text.Encoding]::UTF8.GetBytes($expected)
 $writer.Write($bytes,0,$bytes.Length); $writer.Flush()
 if ((Read-SharedText $logPath) -cne $expected) { throw 'Live shared startup log differs' }
} finally { $writer.Dispose() }
"PASS: read-only startup log remains readable while its writer is open"
