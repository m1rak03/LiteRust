# Admission, one-use sequencing and synthetic helper transport; no UI Automation or user input.
$ErrorActionPreference='Stop'
function Import-FixtureFunction($path,$name) {
    $errors=$null
    $tree=[Management.Automation.Language.Parser]::ParseFile($path,[ref]$null,[ref]$errors)
    if ($errors.Count) { throw "Parse failure in $path" }
    $fn=@($tree.FindAll({param($x) $x -is [Management.Automation.Language.FunctionDefinitionAst] -and $x.Name -ceq $name},$true))
    if ($fn.Count -ne 1) { throw "Expected one definition of $name" }
    return [scriptblock]::Create($fn[0].Extent.Text)
}
$gate=Join-Path $PSScriptRoot 'candidate-close-reviewed-window.ps1'
$upgrade=Join-Path $PSScriptRoot 'test-office-candidate-upgrade-windows.ps1'
if (-not (Test-Path -LiteralPath $gate)) { throw 'Missing owner-bound visible review driver' }
. (Import-FixtureFunction $gate 'Assert-MatchingReview')
. (Import-FixtureFunction $gate 'Invoke-OneReviewedChoice')
. (Import-FixtureFunction $upgrade 'Get-FixtureCloseOrdinal')
# Lifecycle imports Read-Review as an isolated function. Keep the candidate
# trace in the installer-only outer loop; no dependency on its top-level code.
$reader = Import-FixtureFunction $gate 'Read-Review'
if ($reader.Ast.Extent.Text -cmatch 'Trace-CandidateReview') { throw 'Shared lifecycle review reader depends on installer diagnostics' }

$url='http://127.0.0.1:8081/'+('a'*32)+'/evidence'
function Saved($urls,$index){ @{active=$index;tabs=@($urls|ForEach-Object { @{url=$_} })} }
function Refuses([scriptblock]$f){ $fail=$false;try {& $f|Out-Null}catch{$fail=$true};if(-not $fail){throw 'Expected refusal'} }
if ((Get-FixtureCloseOrdinal (Saved @('literust://newtab',$url) 1) $url) -ne 2) {throw 'Wrong ordinal'}
if ((Get-FixtureCloseOrdinal (Saved @($url) 0) $url) -ne 1) {throw 'Wrong single ordinal'}
Refuses {Get-FixtureCloseOrdinal (Saved @($url,$url) 1) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @($url,'https://example.invalid/') 0) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @('literust://newtab',$url) 0) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @($url) 0) 'https://example.invalid/'}
function State([string]$identity='first') { @{identity=$identity;title='Before closing this window';text='Tab 2: unknown';keep='Keep';close='Close window';focused=$true;enabled=$true;visible=$true} }
$script:count=0
Invoke-OneReviewedChoice (State) 2 {State} {param($s)$script:count++}
if ($count -ne 1) { throw 'Expected precisely one choice' }
foreach ($key in @('title','text','keep','close','focused','enabled','visible','identity')) {
    $bad=State
    $bad[$key]=if($bad[$key] -is [bool]){$false}else{'different'}
    Refuses {Invoke-OneReviewedChoice (State) 2 {$bad} {param($s)$script:count++}}
    Refuses {Invoke-OneReviewedChoice $bad 2 {State} {param($s)$script:count++}}
}
Refuses {Invoke-OneReviewedChoice (State) 2 { throw 'Owner lost' } {param($s)$script:count++}}
Refuses {Invoke-OneReviewedChoice (State) 1 {State} {param($s)$script:count++}}
if ($count -ne 1) { throw 'Unexpected side effect on refusal' }
'PASS: exact synthetic visit selection; one matching visible choice; mismatches and owner loss cannot invoke'

# Actual child process transport on disposable synthetic stdout/stderr only.
# Never launch the native UIA driver or send a close request from this fixture.
. (Import-FixtureFunction $upgrade 'Invoke-OwnedReviewHelper')
function Synthetic-ReviewSpec([string]$Body) {
    $spec=[Diagnostics.ProcessStartInfo]::new()
    $spec.FileName=Join-Path $PSHOME $(if($IsWindows){'pwsh.exe'}else{'pwsh'})
    $spec.UseShellExecute=$false
    $spec.CreateNoWindow=$true
    foreach($arg in @('-NoLogo','-NoProfile','-NonInteractive','-Command',$Body)) { $spec.ArgumentList.Add([string]$arg) }
    return $spec
}
$reviewRoot=[IO.Directory]::CreateTempSubdirectory('literust-reviewed-helper-')
try {
    $trace=Join-Path $reviewRoot.FullName 'review-driver.txt'
    $receipt='Confirmed one matching review on the owned installed candidate; process exit checked by caller.'
    $good=Synthetic-ReviewSpec "[Console]::Out.WriteLine('$receipt'); [Console]::Error.WriteLine('synthetic matching review stage'); exit 0"
    $emitted=@(Invoke-OwnedReviewHelper $good $trace)
    $text=Get-Content -LiteralPath $trace -Raw
    if ($emitted.Count -or $text -cnotmatch [regex]::Escape($receipt) -or
        $text -cnotmatch 'synthetic matching review stage' -or $text -cnotmatch 'helper exit=0') {
        throw 'Owned helper receipt or stage stream not captured exactly'
    }
    $bad=Synthetic-ReviewSpec "[Console]::Out.WriteLine('$receipt'); [Console]::Error.WriteLine('synthetic refused owner'); exit 17"
    $failure=$null
    try { Invoke-OwnedReviewHelper $bad $trace } catch { $failure=$_.Exception.Message }
    $text=Get-Content -LiteralPath $trace -Raw
    if ($failure -cnotmatch 'helper exit=17' -or $text -cnotmatch 'helper exit=17' -or
        $text -cnotmatch 'synthetic refused owner') { throw 'Nonzero helper result was not distinctly captured' }
    $missing=Synthetic-ReviewSpec "[Console]::Error.WriteLine('synthetic no visible review'); exit 0"
    $failure=$null
    try { Invoke-OwnedReviewHelper $missing $trace } catch { $failure=$_.Exception.Message }
    $text=Get-Content -LiteralPath $trace -Raw
    if ($failure -cnotmatch 'explicit visible-review receipt' -or $text -cnotmatch 'synthetic no visible review') {
        throw 'Zero exit without an explicit review receipt was accepted or lost diagnostics'
    }
    'PASS: actual child stdout/stderr captured; exact receipt + exit0 only; nonzero and missing review fail separately'
} finally { [IO.Directory]::Delete($reviewRoot.FullName,$true) }
