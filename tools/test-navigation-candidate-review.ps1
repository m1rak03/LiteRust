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
. (Import-FixtureFunction $gate 'Get-CandidateReviewRefusal')
. (Import-FixtureFunction $upgrade 'Get-FixtureCloseOrdinal')
. (Import-FixtureFunction $upgrade 'Test-FixtureToolbarReady')
. (Import-FixtureFunction $gate 'Resolve-CandidateReviewInventory')
# Lifecycle imports Read-Review as an isolated function. Keep the candidate
# trace in the installer-only outer loop; no dependency on its top-level code.
$reader = Import-FixtureFunction $gate 'Read-Review'
if ($reader.Ast.Extent.Text -cmatch 'Trace-CandidateReview') { throw 'Shared lifecycle review reader depends on installer diagnostics' }

$url='http://127.0.0.1:8081/'+('a'*32)+'/evidence'
function Saved($urls,$index){ @{active=$index;tabs=@($urls|ForEach-Object { @{url=$_;title=if($_ -ceq $url){'Fixture evidence'}else{'New tab'}} })} }
function Refuses([scriptblock]$f){ $fail=$false;try {& $f|Out-Null}catch{$fail=$true};if(-not $fail){throw 'Expected refusal'} }
if ((Get-FixtureCloseOrdinal (Saved @('literust://newtab',$url) 1) $url) -ne 2) {throw 'Wrong ordinal'}
Refuses {Get-FixtureCloseOrdinal (Saved @($url) 0) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @($url,'literust://newtab') 0) $url}
$wrongTitle=Saved @('literust://newtab',$url) 1
$wrongTitle.tabs[1].title='Unexpected title'
Refuses {Get-FixtureCloseOrdinal $wrongTitle $url}
Refuses {Get-FixtureCloseOrdinal (Saved @($url,$url) 1) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @($url,'https://example.invalid/') 0) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @('literust://newtab',$url) 0) $url}
Refuses {Get-FixtureCloseOrdinal (Saved @($url) 0) 'https://example.invalid/'}
if (-not (Test-FixtureToolbarReady @('LiteRust 0.22.0 startup','Toolbar JavaScript ready') $true) -or
    (Test-FixtureToolbarReady @('New tab document ready') $true) -or
    (Test-FixtureToolbarReady @('Toolbar JavaScript ready') $false) -or
    (Test-FixtureToolbarReady @('wrong Toolbar JavaScript ready') $true)) {
    throw 'Fresh launch must have its exact toolbar-ready stage and a native frame'
}

# Exercise the exact nested inventory resolver imported from the owned reader.
# Genuine Chromium AX for the real toolbar shows an unnamed paragraph with
# one static complete text child. These synthetic provider projections model
# missing .NET FullDescription/HelpText/TextPattern, as well as every conflict.
$expected='Tab 2: unknown'
function Leaf($text=$expected) { @{Count=1;TextType=$true;Visible=$true;Descendants=0;Text=$text} }
function Match-Inventory($result) {
    if ($result.text -cne $expected -or $result.trace -cnotmatch '^status=match;') { throw 'Expected complete exact accessible inventory' }
}
function Refused-Inventory($result,[string]$reason) {
    if ($null -ne $result.text -or $result.trace -cnotmatch "^status=$reason;") { throw 'Invalid inventory was admitted or misclassified' }
}
foreach ($sample in @(
    (Resolve-CandidateReviewInventory $expected $expected $null $null $null $null $false),
    (Resolve-CandidateReviewInventory $expected $null $expected $null $null $null $false),
    (Resolve-CandidateReviewInventory $expected $null $null $expected $null $null $false),
    (Resolve-CandidateReviewInventory $expected $null $null $null $expected $null $false),
    (Resolve-CandidateReviewInventory $expected $null $null $null '' (Leaf) $false),
    (Resolve-CandidateReviewInventory $expected $expected $expected $expected $expected $null $false),
    (Resolve-CandidateReviewInventory $expected $expected $null $null '' @{Count=0} $false)
)) { Match-Inventory $sample }
$both="Tab 1: unknown $([char]0x00B7) Tab 2: unknown"
foreach ($bad in @($both,'Tab 1: unknown','Tab 2: edits observed',"$expected $([char]0x00B7) Saving notes",'private-test.invalid')) {
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $null $null $null '' (Leaf $bad) $false) 'mismatch'
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $expected $bad $null $null $null $false) 'conflict'
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $bad $null $expected $null $null $false) 'conflict'
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $expected $null $null '' (Leaf $bad) $false) 'conflict'
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $expected $null $null $bad $null $false) 'conflict'
}
foreach ($field in @('Count','TextType','Visible','Descendants','Text')) {
    $leaf=Leaf;$leaf[$field]=switch ($field) {'Count'{2};'TextType'{$false};'Visible'{$false};'Descendants'{1};'Text'{''}}
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $expected $null $null '' $leaf $false) 'ambiguous'
    Refused-Inventory (Resolve-CandidateReviewInventory $expected $null $null $null '' $leaf $false) 'ambiguous'
}
Refused-Inventory (Resolve-CandidateReviewInventory $expected $null $null $null '' @{Count=0} $false) 'missing'
Refused-Inventory (Resolve-CandidateReviewInventory $expected $expected $null $expected $null $null $true) 'oversize'
$actual=Resolve-CandidateReviewInventory $expected $null $expected $null '' (Leaf $both) $false
if ($actual.trace -cne 'status=conflict;help=none;full=match;pattern=none;name=none;leaf=both-tabs') {
    throw 'Expected only fixed complete-channel status labels'
}
'PASS: exact full accessible inventory through unique visible Text leaf or existing full channels; extra row, contradiction, missing, oversized and ambiguous shapes all refuse'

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

# Exercise the exact production settling loop with synthetic samples only.
# Both are enabled/focused; only the second has visible UIA bounds. A transient
# first sample must not be treated as the final read, unlike the old loop.
$driverAst=[Management.Automation.Language.Parser]::ParseFile($gate,[ref]$null,[ref]$null)
$loops=@($driverAst.FindAll({param($node) $node -is [Management.Automation.Language.DoWhileStatementAst]},$true))
if ($loops.Count -ne 1) { throw 'Expected one bounded candidate review settling loop' }
$script:reads=0;$script:stages=@()
function Read-Review { $script:reads++; $sample=State; $sample.visible=($script:reads -ge 2); return $sample }
function Trace-CandidateReview($stage) { $script:stages+= $stage }
$watch=[Diagnostics.Stopwatch]::StartNew()
. ([scriptblock]::Create($loops[0].Extent.Text))
if ($reads -ne 2 -or -not $s.visible -or $stages[-1] -cne 'actionable control sample') {
    throw 'Enabled/focused but invisible initial sample prematurely ended read-only settling'
}
'PASS: actual bounded settling loop waits for visible as well as enabled/focused review, without dispatching input'

# Both samples must still match each exact predicate. Test all fixed failure
# names and the callback's stop point without any UIA objects.
$script:steps=@();$script:syntheticInvokes=0
$progress={param($stage) $script:steps+=$stage; 'synthetic output not a receipt'}
$invoke={param($sample) $script:syntheticInvokes++}
$emitted=@(Invoke-OneReviewedChoice (State) 2 {State} $invoke $progress)
$allSteps=@('checking first review','reading second review','checking second review','checking unchanged identity')
if ($emitted.Count -or ($steps -join ',') -cne ($allSteps -join ',') -or $syntheticInvokes -ne 1) {
    throw 'Diagnostic callback altered normal one-use confirmation sequence'
}
$cases=@(
    @{field='identity';value='';reason='identity'},
    @{field='title';value='wrong title';reason='title'},
    @{field='text';value='wrong inventory';reason='inventory'},
    @{field='keep';value='wrong keep label';reason='buttons'},
    @{field='close';value='wrong close label';reason='buttons'},
    @{field='focused';value=$false;reason='focus'},
    @{field='enabled';value=$false;reason='enabled'},
    @{field='visible';value=$false;reason='visible'}
)
foreach ($case in $cases) {
    $bad=State; $bad[$case.field]=$case.value
    foreach ($phase in @('first','second')) {
        $script:steps=@(); $failure=$null
        try {
            if ($phase -eq 'first') { Invoke-OneReviewedChoice $bad 2 {State} $invoke $progress }
            else { Invoke-OneReviewedChoice (State) 2 {$bad} $invoke $progress }
        } catch { $failure=Get-CandidateReviewRefusal $_.Exception.Message }
        $expectedStage=if($phase -eq 'first'){$allSteps[0]}else{$allSteps[2]}
        if ($failure -cne $case.reason -or $steps[-1] -cne $expectedStage) { throw 'Wrong exact mismatch category or refusal phase' }
    }
}
$steps=@(); $failure=$null
try { Invoke-OneReviewedChoice (State) 2 {State 'changed'} $invoke $progress } catch { $failure=Get-CandidateReviewRefusal $_.Exception.Message }
if ($failure -cne 'identity-changed' -or $steps[-1] -cne $allSteps[3]) { throw 'Changed identity did not remain fatal' }
$steps=@(); $failure=$null
try { Invoke-OneReviewedChoice (State) 2 {throw 'Lost the original foreground candidate frame'} $invoke $progress } catch { $failure=Get-CandidateReviewRefusal $_.Exception.Message }
if ($failure -cne 'owner' -or $steps[-1] -cne $allSteps[1] -or $syntheticInvokes -ne 1) { throw 'Lost owner must refuse before invoking' }
foreach ($unknown in @('private-test.invalid','unexpected candidate review inventory','Unexpected candidate review inventory private-test.invalid')) {
    if (Get-CandidateReviewRefusal $unknown) { throw 'Unknown exception content became a refusal label' }
}
'PASS: both exact visible samples, one invocation, all nine fixed refusal reasons and identity/owner loss preserved'



# Actual child process transport on disposable synthetic stdout/stderr only.
# Never launch the native UIA driver or send a close request from this fixture.
. (Import-FixtureFunction $upgrade 'Get-OwnedReviewProgress')
. (Import-FixtureFunction $upgrade 'Invoke-OwnedReviewHelper')
# Detect a new, unclassified production stage rather than silently hiding it.
$traceStages=[regex]::Matches([IO.File]::ReadAllText($gate),"Trace-CandidateReview '([^']+)'")
$known=@($traceStages | ForEach-Object { Get-OwnedReviewProgress ("candidate review: "+$_.Groups[1].Value) })
if (-not $known.Count -or $known -ccontains 'unreported' -or @($known | Sort-Object -Unique).Count -ne $known.Count) {
    throw 'A production review marker is missing a distinct fixed job-log category'
}
if ((Get-OwnedReviewProgress "not a marker`r`ncandidate review: actionable control sample`r`nCandidate review: review Invoke returned") -cne 'actionable') {
    throw 'Exact-case matching or CRLF handling differs from the child protocol'
}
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
    # Logs may be broadly visible; the failure must contain only an allowlisted
    # category, never raw control text, exception, path or helper stdout.
    $bad=Synthetic-ReviewSpec "[Console]::Out.WriteLine('private-test.invalid'); [Console]::Error.WriteLine('candidate review: child started'); [Console]::Error.WriteLine('candidate review: no complete review dialog/control sample'); [Console]::Error.WriteLine('candidate review: private-test.invalid'); exit 17"
    $failure=$null
    try { Invoke-OwnedReviewHelper $bad $trace } catch { $failure=$_.Exception.Message }
    if ($failure -cne 'Owned candidate review helper exit=17; stage=no-controls; see navigation-reviewed-close-driver.txt') {
        throw 'Helper failure did not expose the last known stage and only fixed text'
    }
    $bad=Synthetic-ReviewSpec "[Console]::Error.WriteLine('candidate review: close request dispatched once private-test.invalid'); exit 8"
    $failure=$null
    try { Invoke-OwnedReviewHelper $bad $trace } catch { $failure=$_.Exception.Message }
    if ($failure -cne 'Owned candidate review helper exit=8; stage=unreported; see navigation-reviewed-close-driver.txt') {
        throw 'Unrecognized helper diagnostics were not kept private'
    }
    $callbackStages=@($allSteps | ForEach-Object { Get-OwnedReviewProgress ("candidate review: "+$_) })
    if (($callbackStages -join ',') -cne 'first-check,second-read,second-check,identity-check' -or
        @((@($known)+$callbackStages) | Sort-Object -Unique).Count -ne (@($known)+$callbackStages).Count) {
        throw 'Shared confirmation callback missing a distinct fixed job-log category'
    }
    foreach ($reason in @('identity','title','inventory','buttons','focus','enabled','visible','identity-changed','owner')) {
        if ((Get-OwnedReviewProgress ("candidate review: checking second review"+"`r`ncandidate review refusal: "+$reason)) -cne "second-check; refusal=$reason") {
            throw 'Fixed refusal reason parser did not round-trip'
        }
    }
    $bad=Synthetic-ReviewSpec "[Console]::Out.WriteLine('private-test.invalid'); [Console]::Error.WriteLine('candidate review: checking first review'); [Console]::Error.WriteLine('candidate review refusal: inventory'); [Console]::Error.WriteLine('candidate review refusal: private-test.invalid'); exit 18"
    $failure=$null
    try { Invoke-OwnedReviewHelper $bad $trace } catch { $failure=$_.Exception.Message }
    if ($failure -cne 'Owned candidate review helper exit=18; stage=first-check; refusal=inventory; see navigation-reviewed-close-driver.txt') {
        throw 'Helper mismatch diagnostics disclosed unknown content or lost the exact fixed category'
    }
    'PASS: exact allowlisted helper stages and nine refusal labels only; dynamic diagnostics remain private'
    $inventoryNote='status=conflict;help=none;full=match;pattern=none;name=none;leaf=both-tabs'
    $bad=Synthetic-ReviewSpec "[Console]::Error.WriteLine('candidate review: checking first review'); [Console]::Error.WriteLine('candidate review inventory: $inventoryNote'); [Console]::Error.WriteLine('candidate review inventory: status=private-test.invalid'); [Console]::Error.WriteLine('candidate review refusal: inventory'); exit 19"
    $failure=$null
    try { Invoke-OwnedReviewHelper $bad $trace } catch { $failure=$_.Exception.Message }
    if ($failure -cne "Owned candidate review helper exit=19; stage=first-check; refusal=inventory; $inventoryNote; see navigation-reviewed-close-driver.txt") {
        throw 'Complete-channel diagnostic did not retain only allowlisted categorical evidence'
    }
    if ((Get-OwnedReviewProgress ("candidate review: checking first review"+"`ncandidate review inventory: "+$inventoryNote+"`ncandidate review refusal: owner")) -cne 'first-check; refusal=owner') {
        throw 'Stale inventory diagnostic was attached to a different refusal'
    }
    'PASS: categorical inventory-channel evidence through actual failing child; unrelated and unknown diagnostic labels remain private'

    $missing=Synthetic-ReviewSpec "[Console]::Error.WriteLine('synthetic no visible review'); exit 0"
    $failure=$null
    try { Invoke-OwnedReviewHelper $missing $trace } catch { $failure=$_.Exception.Message }
    $text=Get-Content -LiteralPath $trace -Raw
    if ($failure -cnotmatch 'explicit visible-review receipt' -or $text -cnotmatch 'synthetic no visible review') {
        throw 'Zero exit without an explicit review receipt was accepted or lost diagnostics'
    }
    'PASS: actual child stdout/stderr captured; exact receipt + exit0 only; nonzero and missing review fail separately'
} finally { [IO.Directory]::Delete($reviewRoot.FullName,$true) }
