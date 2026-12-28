# Private fixture driver: legacy Windows PowerShell loads the inbox desktop UIA assemblies.
# Only used by the navigation candidate's verified, virgin, GitHub-hosted upgrade run.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][int]$OwnerId,
    [Parameter(Mandatory)][long]$StartTicks,
    [Parameter(Mandatory)][long]$Frame,
    [Parameter(Mandatory)][ValidateRange(1,24)][int]$Ordinal
)
$ErrorActionPreference='Stop'
function Assert-MatchingReview($s,[int]$index) {
    # Fixed categories only: never log UIA text, titles or window contents.
    if (-not $s -or -not $s.identity) { throw 'No uniquely identified candidate window review' }
    if ($s.title -cne 'Before closing this window') { throw 'Unexpected candidate review title' }
    if ($s.text -cne "Tab ${index}: unknown") {
        # Only categorical diagnostics from the owned reader. Never emit UIA
        # text or dynamically rendered exception content in the job log.
        if ($s.inventoryTrace -cmatch '^status=(missing|mismatch|conflict|oversize|ambiguous);help=(none|match|other-tab|both-tabs|edited|other);full=(none|match|other-tab|both-tabs|edited|other);pattern=(none|match|other-tab|both-tabs|edited|other);name=(none|match|other-tab|both-tabs|edited|other);leaf=(none|match|other-tab|both-tabs|edited|other)$') {
            [Console]::Error.WriteLine("candidate review inventory: $($s.inventoryTrace)")
        }
        throw 'Unexpected candidate review inventory'
    }
    if ($s.keep -cne 'Keep' -or $s.close -cne 'Close window') { throw 'Unexpected candidate review buttons' }
    if ($s.focused -ne $true) { throw 'Candidate review Keep lacks focus' }
    if ($s.enabled -ne $true) { throw 'Candidate review buttons not enabled' }
    if ($s.visible -ne $true) { throw 'Candidate review not visible' }
}
function Invoke-OneReviewedChoice($first,[int]$index,[scriptblock]$reread,[scriptblock]$invoke,[scriptblock]$progress={}) {
    # Optional non-input diagnostics. The lifecycle driver imports this
    # function without the installer-specific callback.
    [void](& $progress 'checking first review')
    Assert-MatchingReview $first $index
    [void](& $progress 'reading second review')
    $last=& $reread
    [void](& $progress 'checking second review')
    Assert-MatchingReview $last $index
    [void](& $progress 'checking unchanged identity')
    if ($first.identity -cne $last.identity) { throw 'Window review or controls changed before confirmation' }
    & $invoke $last
}
function Get-CandidateReviewRefusal([string]$Message) {
    # Map only exact fixed exceptions from the fixture predicates. A UIA
    # provider error or arbitrary exception text never becomes a CI label.
    switch -CaseSensitive -Exact ($Message) {
        'No uniquely identified candidate window review' { return 'identity' }
        'Unexpected candidate review title' { return 'title' }
        'Unexpected candidate review inventory' { return 'inventory' }
        'Unexpected candidate review buttons' { return 'buttons' }
        'Candidate review Keep lacks focus' { return 'focus' }
        'Candidate review buttons not enabled' { return 'enabled' }
        'Candidate review not visible' { return 'visible' }
        'Window review or controls changed before confirmation' { return 'identity-changed' }
        'Lost the original foreground candidate frame' { return 'owner' }
    }
}
$script:lastCandidateReviewStage=$null
function Trace-CandidateReview([string]$Stage) {
    if ($script:lastCandidateReviewStage -cne $Stage) {
        $script:lastCandidateReviewStage=$Stage
        [Console]::Error.WriteLine("candidate review: $Stage")
    }
}
Trace-CandidateReview 'child started'
if ($env:OS -cne 'Windows_NT' -or $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    $env:GITHUB_ACTIONS -cne 'true' -or $env:GITHUB_REPOSITORY -cne 'm1rak03/LiteRust' -or
    $env:GITHUB_EVENT_NAME -cnotin @('push','workflow_dispatch') -or
    $env:GITHUB_REF -cne 'refs/heads/dot/0.22.0-navigation' -or
    $env:GITHUB_WORKFLOW_REF -cne "m1rak03/LiteRust/.github/workflows/windows-build.yml@$env:GITHUB_REF" -or
    $env:GITHUB_SHA -cnotmatch '^[0-9a-f]{40}$' -or
    $env:TESTED_BROWSER_SHA256 -cnotmatch '^[0-9a-f]{64}$' -or $OwnerId -le 0 -or $Frame -eq 0) {
    throw 'Not the checked navigation installer fixture'
}
Trace-CandidateReview 'checked host environment'
. ([IO.Path]::Combine($PSScriptRoot,'fixture-windows-powershell.ps1'))
Enter-FixtureSystemPowerShell
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
Trace-CandidateReview 'loaded in-box UIA assemblies'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class CandidateFrame {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
}
'@
$proc=Get-Process -Id $OwnerId -ErrorAction Stop
$exe=Join-Path $env:LOCALAPPDATA 'Programs\LiteRust\literust-browser.exe'
$hwnd=[IntPtr]$Frame
function Assert-OwnedForeground {
    $proc.Refresh()
    [uint32]$pidForFrame=0
    if ($proc.HasExited -or $proc.StartTime.ToUniversalTime().Ticks -ne $StartTicks -or
        $proc.MainModule.FileName -ine $exe -or $proc.MainWindowHandle -ne $hwnd -or
        [CandidateFrame]::GetWindowThreadProcessId($hwnd,[ref]$pidForFrame) -eq 0 -or $pidForFrame -ne $OwnerId -or
        [CandidateFrame]::GetForegroundWindow() -ne $hwnd) { throw 'Lost the original foreground candidate frame' }
}
function Find-UniqueId($root,[string]$id) {
    $cond=[Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty,$id)
    $matches=$root.FindAll([Windows.Automation.TreeScope]::Descendants,$cond)
    if ($matches.Count -gt 1) { throw "Ambiguous control: $id" }
    if ($matches.Count -eq 1) { return $matches.Item(0) }
}
function Test-Visible($control) {
    $r=$control.Current.BoundingRectangle
    return (-not $control.Current.IsOffscreen -and -not $r.IsEmpty -and $r.Width -gt 0 -and $r.Height -gt 0)
}
function Read-Review {
    Assert-OwnedForeground
    # No desktop enumeration or search in other windows. IDs and source labels
    # belong to the browser toolbar; the owned loopback page has no such controls.
    $root=[Windows.Automation.AutomationElement]::FromHandle($hwnd)
    if ($root.Current.ProcessId -ne $OwnerId) { throw 'Wrong UIA root process' }
    $dialog=Find-UniqueId $root 'smart-close-dialog'
    if (-not $dialog) { return }
    $keep=Find-UniqueId $dialog 'smart-close-keep'
    $close=Find-UniqueId $dialog 'smart-close-confirm'
    if (-not $keep -or -not $close) { return }
    if ($keep.Current.ControlType -ne [Windows.Automation.ControlType]::Button -or
        $close.Current.ControlType -ne [Windows.Automation.ControlType]::Button) { throw 'Not the review buttons' }
    # All possible complete readings of the exact owned inventory. Chromium
    # exposes <p> as unnamed with a single static text child. Only that
    # unique, visible Text leaf is eligible if the paragraph has no complete
    # name or TextPattern. Never look for matching text anywhere else.
    function Resolve-CandidateReviewInventory([string]$Expected,$Help,$Full,$Pattern,$Name,$Leaf,[bool]$Oversize) {
        function Category($Value) {
            if ($Value -isnot [string] -or $Value.Length -eq 0) { return 'none' }
            if ($Value -ceq $Expected) { return 'match' }
            if ($Value -cin @('Tab 1: unknown','Tab 2: unknown')) { return 'other-tab' }
            if ($Value -ceq ("Tab 1: unknown $([char]0x00B7) Tab 2: unknown")) { return 'both-tabs' }
            if ($Value -cin @('Tab 1: edits observed','Tab 2: edits observed')) { return 'edited' }
            return 'other'
        }
        $leafText=$null;$ambiguous=$false
        if ($null -ne $Leaf) {
            if ($Leaf.Count -eq 1 -and $Leaf.TextType -eq $true -and $Leaf.Visible -eq $true -and
                $Leaf.Descendants -eq 0 -and $Leaf.Text -is [string] -and $Leaf.Text.Length -gt 0) {
                $leafText=$Leaf.Text
            } elseif ($Leaf.Count -ne 0) { $ambiguous=$true }
        }
        $channels=@($Help,$Full,$Pattern,$Name,$leafText)
        $available=@($channels | Where-Object { $_ -is [string] -and $_.Length -gt 0 })
        $status='missing';$text=$null
        if ($Oversize) { $status='oversize' }
        elseif ($ambiguous) { $status='ambiguous' }
        elseif ($available.Count -gt 0) {
            # No exact substring, preferred-channel override, or truncation:
            # every nonempty complete reading must agree.
            $first=$available[0]
            if (@($available | Where-Object { $_ -cne $first }).Count) { $status='conflict' }
            elseif ($first -cne $Expected) { $status='mismatch' }
            else { $status='match';$text=$first }
        }
        return @{text=$text;trace=("status=$status;help=$(Category $Help);full=$(Category $Full);pattern=$(Category $Pattern);name=$(Category $Name);leaf=$(Category $leafText)")}
    }
    $expected="Tab ${Ordinal}: unknown"
    $help=$dialog.Current.HelpText
    $fullText=$null;$patternText=$null;$paragraphName=$null;$leaf=$null;$oversize=$false
    # UIA_FullDescriptionPropertyId (Windows SDK). Older .NET Framework
    # clients may not register this property; only use it when supported.
    $full=[Windows.Automation.AutomationProperty]::LookupById(30159)
    if ($null -ne $full) { $fullText=$dialog.GetCurrentPropertyValue($full,$true) }
    $p=Find-UniqueId $dialog 'smart-close-text'
    if ($p) {
        $paragraphName=$p.Current.Name
        $textPattern=$null
        if ($p.TryGetCurrentPattern([Windows.Automation.TextPattern]::Pattern,[ref]$textPattern)) {
            $raw=$textPattern.DocumentRange.GetText(129)
            # If the bounded call reached its limit, it is not complete.
            # Preserve only the existing TextPattern framing trim, never
            # accept an expected prefix followed by arbitrary content.
            if ($raw.Length -ge 129) { $oversize=$true }
            else { $patternText=$raw.Trim() }
        }
        if (-not $oversize -and [string]::IsNullOrEmpty($paragraphName) -and [string]::IsNullOrEmpty($patternText)) {
            $children=$p.FindAll([Windows.Automation.TreeScope]::Children,[Windows.Automation.Condition]::TrueCondition)
            $leaf=@{Count=$children.Count}
            if ($children.Count -eq 1) {
                $child=$children.Item(0)
                $leaf.TextType=($child.Current.ControlType -eq [Windows.Automation.ControlType]::Text)
                $leaf.Visible=Test-Visible $child
                $leaf.Descendants=$child.FindAll([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.Condition]::TrueCondition).Count
                $leaf.Text=$child.Current.Name
            }
        }
    }
    $inventory=Resolve-CandidateReviewInventory $expected $help $fullText $patternText $paragraphName $leaf $oversize
    $identified=@($dialog,$keep,$close)
    if ($inventory.text -ceq $expected -and $p) {
        # If the owned paragraph/leaf participated in a successful full
        # reading, it too must survive unchanged between the two samples.
        $identified+=@($p)
        if ($leaf -and $leaf.Count -eq 1) { $identified+=@($child) }
    }
    $ids=@($identified | ForEach-Object { $_.GetRuntimeId() -join '.' })
    if ($ids.Count -ne $identified.Count -or @($ids | Where-Object { $_ -notmatch '^-?\d+(?:\.-?\d+)+$' }).Count -or
        @($ids | Select-Object -Unique).Count -ne $identified.Count) { throw 'Missing or duplicated run-time identities' }
    $identity=$ids -join '/'
    return @{identity=$identity;title=$dialog.Current.Name;text=$inventory.text;inventoryTrace=$inventory.trace;keep=$keep.Current.Name;close=$close.Current.Name
        focused=$keep.Current.HasKeyboardFocus;enabled=($keep.Current.IsEnabled -and $close.Current.IsEnabled)
        visible=((Test-Visible $dialog) -and (Test-Visible $keep) -and (Test-Visible $close));target=$close}
}
Assert-OwnedForeground
if ((Get-ExactFixtureSha256 $exe) -cne $env:TESTED_BROWSER_SHA256) {
    throw 'Installed process image differs from the tested candidate'
}
Assert-OwnedForeground
Trace-CandidateReview 'exact foreground image verified; requesting close once'
if (-not $proc.CloseMainWindow()) { throw 'Original candidate frame rejected the close request' }
Trace-CandidateReview 'close request dispatched once'
$watch=[Diagnostics.Stopwatch]::StartNew()
do {
    $s=Read-Review
    # A disabled Checking... prompt is not the final actionable review.
    if ($s -and $s.enabled -and $s.focused -and $s.visible) { Trace-CandidateReview 'actionable control sample'; break }
    if ($s) { Trace-CandidateReview 'waiting for visible enabled focused review' }
    else { Trace-CandidateReview 'no complete review dialog/control sample' }
    Start-Sleep -Milliseconds 100
} while ($watch.Elapsed.TotalSeconds -lt 8)
try {
    Invoke-OneReviewedChoice $s $Ordinal { Read-Review } {
        param($review)
        Trace-CandidateReview 'reading Invoke pattern'
        $pattern=$review.target.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
        Trace-CandidateReview 'checking foreground before Invoke'
        Assert-OwnedForeground
        Trace-CandidateReview 'matching unchanged review and exact owner verified; invoking once'
        $pattern.Invoke() # exactly once via the identified visible accessibility button
        Trace-CandidateReview 'review Invoke returned'
    } { param($stage) Trace-CandidateReview $stage }
} catch {
    $refusal=Get-CandidateReviewRefusal $_.Exception.Message
    if ($refusal) { [Console]::Error.WriteLine("candidate review refusal: $refusal") }
    throw
}
[Console]::Out.WriteLine('Confirmed one matching review on the owned installed candidate; process exit checked by caller.')
