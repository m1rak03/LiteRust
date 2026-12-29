# Pure tests of the fixture driver policy: no Windows input or UIA on any OS.
$ErrorActionPreference='Stop'
& ([IO.Path]::Combine($PSScriptRoot,'test-fixture-windows-powershell.ps1'))
. (Join-Path $PSScriptRoot 'test-window-lifecycle-close-policy.ps1')
$errors=$null
$tree=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'candidate-close-reviewed-window.ps1'),[ref]$null,[ref]$errors)
if ($errors.Count) {throw 'Review helper parse failure'}
foreach($name in @('Assert-MatchingReview','Invoke-OneReviewedChoice')) {
    $defs=@($tree.FindAll({param($node)$node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $name},$true))
    if($defs.Count -ne 1) {throw 'Review helper ambiguity'}
    . ([scriptblock]::Create($defs[0].Extent.Text))
}
function Refuses([scriptblock]$f){$ok=$false;try{&$f|Out-Null}catch{$ok=$true};if(-not $ok){throw 'Expected refusal'}}
function Assert-Result([bool]$expected,[bool]$actual){if($expected -ne $actual){throw "Expected $expected got $actual"}}
# Original fixture predicate could not distinguish these: a correct disk count
# plus a live process is not proof of which original top-level window survived.
Assert-Result $false (Test-FixtureCloseOutcome @(100,200) 100 @(100,200) $false $true)
Assert-Result $false (Test-FixtureCloseOutcome @(100,200) 100 @(200) $false $true)
Assert-Result $true (Test-FixtureCloseOutcome @(100,200) 100 @(200) $false $false)
Refuses {Test-FixtureCloseOutcome @(100,200) 100 @(100) $false $true}
Refuses {Test-FixtureCloseOutcome @(100,200) 100 @(300) $false $false}
Refuses {Test-FixtureCloseOutcome @(100,200) 100 @() $true $false}
Refuses {Test-FixtureCloseOutcome @(100,200) 100 @(200,200) $false $false}
Assert-Result $false (Test-FixtureCloseOutcome @(100) 100 @() $false $true)
Assert-Result $false (Test-FixtureCloseOutcome @(100) 100 @() $false $false)
Assert-Result $true (Test-FixtureCloseOutcome @(100) 100 @() $true $false)
'PASS: exact sibling, actual destroyed target, final process exit; pending/hide/replace/wrong sibling not success'

# Native close is already dispatched. A focus transfer is NOT a reason to
# send another close, reacquire focus, or read a foreign review. Actual
# destruction and exact-sibling/process outcome remain separate requirements.
foreach ($sample in @(
    @{front=100;category='target';mode='review-ready'},
    @{front=200;category='original-sibling';mode='passive-original-sibling'},
    @{front=0;category='none';mode='passive-none'},
    @{front=300;category='foreign-or-other';mode='passive-foreign-or-other'}
)) {
    $category=Get-FixtureCloseFocus @(100,200) 100 $sample.front
    if ($category -cne $sample.category) {throw 'Wrong exact focus category'}
    $mode=Advance-FixtureCloseObservation 'review-ready' $category $false
    if ($mode -cne $sample.mode) {throw 'Wrong review/observation mode'}
    if ($category -cne 'target') {
        if ((Advance-FixtureCloseObservation $mode 'target' $false) -cne $mode) {throw 'Lost-focus operation rearmed'}
        # A still-alive target does not count as success, regardless of focus.
        Assert-Result $false (Test-FixtureCloseOutcome @(100,200) 100 @(100,200) $false $true)
    }
}
if ((Get-FixtureCloseFocus @(100) 100 200) -cne 'foreign-or-other') {throw 'Unowned sibling fabricated'}
foreach ($focus in @('target','original-sibling','none','foreign-or-other')) {
    if ((Advance-FixtureCloseObservation 'review-ready' $focus $true) -cne 'passive-confirmed') {throw 'Confirmation did not permanently lock input'}
    if ((Advance-FixtureCloseObservation 'passive-confirmed' $focus $true) -cne 'passive-confirmed' -or
        (Advance-FixtureCloseObservation 'passive-confirmed' $focus $false) -cne 'passive-confirmed') {throw 'Repeated action rearmed'}
}
Refuses {Get-FixtureCloseFocus @(100,100) 100 200}
Refuses {Advance-FixtureCloseObservation 'review-ready' 'invented' $false}
Refuses {Advance-FixtureCloseObservation 'passive-original-sibling' 'target' $true}
Refuses {Advance-FixtureCloseObservation 'passive-foreign-or-other' 'target' $true}
if ((Advance-FixtureCloseObservation 'passive-target-destroyed' 'target' $false) -cne 'passive-target-destroyed') {throw 'Destroyed target rearmed'}
# Exact fixture-focus exception marker survives PowerShell throw/catch.
$sample=[InvalidOperationException]::new('static focus-loss test')
$sample.Data['LiteRustFixtureFocusLoss']='original-sibling'
try {throw $sample} catch {
    if ($_.Exception.Data['LiteRustFixtureFocusLoss'] -cne 'original-sibling') {throw 'Foreground-only exception category lost'}
}
'PASS: post-dispatch focus categories; passive mode never re-arms action, after confirmation never read or act again'
function Review { @{identity='a/b/c';title='Before closing this window';text='Tab 1: unknown';keep='Keep';close='Close window';focused=$true;enabled=$true;visible=$true} }
$script:choices=0
Invoke-FixtureHomeReview $true (Review) {Review} {param($s)$script:choices++}
Refuses {Invoke-FixtureHomeReview $false (Review) {Review} {param($s)$script:choices++}}
foreach($field in @('identity','title','text','keep','close','focused','enabled','visible')){
    $bad=Review
    $bad[$field]=if($bad[$field] -is [bool]){$false}else{'unexpected'}
    Refuses {Invoke-FixtureHomeReview $true (Review) {$bad} {param($s)$script:choices++}}
}
foreach($text in @('Tab 2: unknown','Tab 1: edits observed','Checking tabs and drafts…','Toolbar drafts: unknown','Tab 1: unknown · Saving notes')){
    $bad=Review;$bad.text=$text
    Refuses {Invoke-FixtureHomeReview $true $bad {Review} {param($s)$script:choices++}}
}
Refuses {Invoke-FixtureHomeReview $true (Review) {throw 'Owner/foreground lost'} {param($s)$script:choices++}}
if ($choices -ne 1) {throw 'Expected exactly one authorized synthetic confirmation'}
'PASS: only matching sole synthetic Home unknown reviewed; no second action after wrong/blocked/edited/owner-lost state'
