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
# After the exact WM_CLOSE was dispatched, native focus can transfer before
# the dying HWND disappears (including transfer to an original sibling).
# This classifier grants no input; only "review-ready" can permit a fresh
# owner-bound review. Passive states cannot re-arm even if focus returns.
function Get-FixtureCloseFocus($initial,[long]$target,[long]$foreground) {
    if ($initial.Count -notin @(1,2) -or $target -eq 0 -or $target -notin $initial -or
        @($initial | Where-Object { $_ -eq 0 }).Count -or
        @($initial | Select-Object -Unique).Count -ne $initial.Count) { throw 'Invalid initial frame inventory' }
    if ($foreground -eq $target) { return 'target' }
    if ($foreground -in $initial) { return 'original-sibling' }
    if ($foreground -eq 0) { return 'none' }
    return 'foreign-or-other'
}
function Advance-FixtureCloseObservation([string]$mode,[string]$focus,[bool]$confirmed) {
    if ($mode -cnotin @('review-ready','passive-original-sibling','passive-none','passive-foreign-or-other','passive-target-destroyed','passive-confirmed') -or
        $focus -cnotin @('target','original-sibling','none','foreign-or-other')) { throw 'Invalid close observation state' }
    if ($confirmed) {
        if ($mode -cnotin @('review-ready','passive-confirmed')) { throw 'Confirmation cannot follow passive observation' }
        return 'passive-confirmed'
    }
    if ($mode -cne 'review-ready' -or $focus -ceq 'target') { return $mode }
    return "passive-$focus"
}
function Invoke-FixtureHomeReview([bool]$hasHome,$first,[scriptblock]$reread,[scriptblock]$invoke) {
    if (-not $hasHome) { throw 'Unexpected review for a History-only synthetic frame' }
    # Exactly the sole synthetic Home tab may be classified unknown; never
    # confirm edited content, busy state, unknown toolbar drafts, or another row.
    Invoke-OneReviewedChoice $first 1 $reread $invoke
}
