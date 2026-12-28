# Pure admission and one-use sequencing tests; no UI Automation or user input.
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
