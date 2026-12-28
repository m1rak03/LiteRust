# Pure admission and sequencing helpers for the lifecycle acceptance fixture.
function Assert-FixtureFrames($expected,$actual) {
    if ($expected.Count -lt 1 -or $expected.Count -gt 2 -or $actual.Count -ne $expected.Count -or
        @($expected | Where-Object { $_ -eq 0 }).Count -or
        @($expected | Select-Object -Unique).Count -ne $expected.Count -or
        @($actual | Where-Object { $_ -notin $expected }).Count -or
        @($actual | Select-Object -Unique).Count -ne $actual.Count) {
        throw 'Changed or ambiguous owned browser frames'
    }
}
function Test-FixtureCloseOutcome($initial,[long]$target,$remaining,[bool]$exited,[bool]$targetAlive) {
    if ($initial.Count -notin @(1,2) -or $target -notin $initial -or
        @($initial | Select-Object -Unique).Count -ne $initial.Count) { throw 'Invalid initial frame inventory' }
    if ($target -in $remaining) {
        if ($exited) { throw 'Owner process exited while its original frame still exists' }
        Assert-FixtureFrames $initial $remaining
        return $false
    }
    $siblings=@($initial | Where-Object { $_ -ne $target })
    if ($targetAlive) {
        if ($exited) { throw 'Exited owner still has original frame' }
        if ($siblings.Count) { Assert-FixtureFrames $siblings $remaining }
        elseif ($remaining.Count) { throw 'Unexpected replacement browser frame' }
        return $false # hidden/disabled is not destruction
    }
    if ($siblings.Count) {
        if ($exited) { throw 'Closing target also exited sibling process' }
        Assert-FixtureFrames $siblings $remaining
        return $true
    }
    if ($remaining.Count) { throw 'Unexpected replacement browser frame' }
    return $exited
}
function Invoke-FixtureHomeReview([bool]$hasHome,$first,[scriptblock]$reread,[scriptblock]$invoke) {
    if (-not $hasHome) { throw 'Unexpected review for a History-only synthetic frame' }
    # Exactly the sole synthetic Home tab may be classified unknown; never
    # confirm edited content, busy state, unknown toolbar drafts, or another row.
    Invoke-OneReviewedChoice $first 1 $reread $invoke
}
