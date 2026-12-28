# Private driver for test-window-lifecycle.ps1. In-box Windows PowerShell provides
# the desktop UIA client. No screen-wide keyboard/mouse actions or IPC injection.
param(
    [Parameter(Mandatory)][int]$OwnerId,
    [Parameter(Mandatory)][long]$StartTicks,
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$ImageHash,
    [Parameter(Mandatory)][string]$Fixture,
    [Parameter(Mandatory)][string]$WindowTitle,
    [Parameter(Mandatory)][ValidateRange(1,2)][int]$ExpectedCount,
    [Parameter(Mandatory)][string]$ExpectedLayouts
)
$ErrorActionPreference = 'Stop'
. ([IO.Path]::Combine($PSScriptRoot,'fixture-windows-powershell.ps1'))
Enter-FixtureSystemPowerShell
. (Join-Path $PSScriptRoot 'test-window-lifecycle-close-policy.ps1')
# Reuse the checked upgrade-review predicate and accessibility readers without
# executing its separate, installer-specific top-level workflow.
$errors=$null
$gate=[Management.Automation.Language.Parser]::ParseFile((Join-Path $PSScriptRoot 'candidate-close-reviewed-window.ps1'),[ref]$null,[ref]$errors)
if ($errors.Count) { throw 'Cannot parse matching review reader' }
foreach ($name in @('Assert-MatchingReview','Invoke-OneReviewedChoice','Find-UniqueId','Test-Visible','Read-Review')) {
    $defs=@($gate.FindAll({param($node) $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -ceq $name},$true))
    if ($defs.Count -ne 1) { throw "Expected one exact review helper: $name" }
    . ([scriptblock]::Create($defs[0].Extent.Text))
}
$parent=if ($env:RUNNER_TEMP) {$env:RUNNER_TEMP} else {[IO.Path]::GetTempPath()}
$folder=Get-Item -LiteralPath $Fixture
if ($env:OS -cne 'Windows_NT' -or
    $folder.Name -cnotmatch '^literust-window-test-[a-f0-9]{32}$' -or
    $folder.Parent.FullName -ine (Get-Item -LiteralPath $parent).FullName -or
    $folder.FullName -ine $env:LOCALAPPDATA -or
    ($folder.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
    $WindowTitle -cnotmatch '^LiteRust [0-9]+\.[0-9]+\.[0-9]+(?:-alpha\.[0-9]+)?$' -or
    $ImageHash -cnotmatch '^[a-f0-9]{64}$' -or
    (Get-ExactFixtureSha256 $Exe) -cne $ImageHash) {
    throw 'Not the launched synthetic lifecycle fixture'
}
$expected=@($ExpectedLayouts -csplit ',')
if ($expected.Count -ne $ExpectedCount -or @($expected|Where-Object {$_ -cnotin @('both','home','history')}).Count) {throw 'Unexpected fixture layout inventory'}
$proc=Get-Process -Id $OwnerId -ErrorAction Stop
[void]$proc.Handle # bind the original process object before any exit can occur
function Assert-Owner {
    $proc.Refresh()
    if ($proc.HasExited -or $proc.StartTime.ToUniversalTime().Ticks -ne $StartTicks -or
        $proc.MainModule.FileName -ine $Exe) { throw 'Lost original fixture process or image' }
}
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class LifecycleFrame {
    public delegate bool EnumCallback(IntPtr h, IntPtr l);
    [DllImport("user32.dll", SetLastError=true)] static extern bool EnumWindows(EnumCallback callback, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flag);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll", SetLastError=true, ExactSpelling=true)] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr w, IntPtr l);
    public static bool Matches(IntPtr h, uint owner, string title) {
        uint p;
        if (GetWindowThreadProcessId(h, out p)==0 || p!=owner || !IsWindowVisible(h) ||
            !IsWindowEnabled(h) || IsIconic(h) || GetAncestor(h,2)!=h || GetWindow(h,4)!=IntPtr.Zero) return false;
        var b=new StringBuilder(256);
        if(GetClassName(h,b,b.Capacity)==0 || b.ToString()!="Window Class") return false;
        b.Clear();
        return GetWindowText(h,b,b.Capacity)!=0 && b.ToString()==title;
    }
    public static long[] Frames(uint owner,string title) {
        var result=new List<long>();
        if(!EnumWindows((h,l)=>{if(Matches(h,owner,title))result.Add(h.ToInt64());return true;},IntPtr.Zero))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return result.ToArray();
    }
}
'@
function Get-Frames { @([LifecycleFrame]::Frames([uint32]$OwnerId,$WindowTitle)) }
function Get-Root([IntPtr]$frame) {
    $r=[Windows.Automation.AutomationElement]::FromHandle($frame)
    if ($r.Current.ProcessId -ne $OwnerId) { throw 'Wrong accessibility frame owner' }
    return $r
}
function Assert-RequestedForeground([string]$Stage) {
    $focus=Get-FixtureCloseFocus $initial ($hwnd.ToInt64()) ([LifecycleFrame]::GetForegroundWindow().ToInt64())
    if ($focus -cne 'target') {
        $problem=[InvalidOperationException]::new("Lost original foreground lifecycle frame: stage=$Stage; focus=$focus")
        # Only this precise observation can turn a post-dispatch, read-only
        # review lookup into a passive wait. No other exception grants input.
        $problem.Data['LiteRustFixtureFocusLoss']=$focus
        throw $problem
    }
}
function Assert-OwnedForeground([string]$Stage='review-read') {
    Assert-Owner
    Assert-RequestedForeground $Stage
    Assert-FixtureFrames $initial @(Get-Frames)
    Assert-RequestedForeground $Stage
}
# Native foreground identity and visible internal page controls are readiness
# conditions. A count of toolbar startup messages alone does not prove either.
Assert-Owner
$watch=[Diagnostics.Stopwatch]::StartNew()
$prior=@();$hwnd=[IntPtr]::Zero;$initial=@();$hasHome=$false;$requestedFocus=$false
while ($watch.Elapsed.TotalSeconds -lt 20) {
    Assert-Owner
    $frames=@(Get-Frames | Sort-Object)
    if ($frames.Count -ne $ExpectedCount -or ($frames -join ',') -cne ($prior -join ',')) {
        $prior=$frames;Start-Sleep -Milliseconds 100;continue
    }
    $front=[LifecycleFrame]::GetForegroundWindow().ToInt64()
    if ($front -notin $frames) {
        if (-not $requestedFocus) {
            Assert-Owner
            if (-not [LifecycleFrame]::Matches([IntPtr]$frames[0],[uint32]$OwnerId,$WindowTitle)) {throw 'Candidate frame changed before activation'}
            [void][LifecycleFrame]::SetForegroundWindow([IntPtr]$frames[0])
            $requestedFocus=$true
        }
        Start-Sleep -Milliseconds 100;continue
    }
    $found=@();$activeShape=$null
    foreach ($frame in $frames) {
        $root=Get-Root ([IntPtr]$frame)
        $button=Find-UniqueId $root 'window-close'
        $editor=Find-UniqueId $root 'home-edit-toggle'
        $search=Find-UniqueId $root 'q'
        $history=Find-UniqueId $root 'history-list-mode'
        # The footer editor proves the Home script initialized; its button
        # may be below the fold, so check the visible search field instead.
        if ([bool]$editor -ne [bool]$search) { break }
        $h=[bool]($editor -and $search)
        if (-not $button -or -not $button.Current.IsEnabled -or (-not $h -and -not $history)) { break }
        $shape=if ($h -and $history) {'both'} elseif($h) {'home'} else {'history'}
        if ($frame -eq $front) {
            if (-not (Test-Visible $button) -or ($h -and -not (Test-Visible $search)) -or
                ($history -and -not (Test-Visible $history))) {break}
            $activeShape=$shape
        }
        $found+=$shape
    }
    if ($activeShape -and (($found|Sort-Object) -join ',') -ceq ($expected -join ',')) {
        $initial=$frames;$hwnd=[IntPtr]$front;$hasHome=$activeShape -in @('home','both');break
    }
    Start-Sleep -Milliseconds 100
}
if ($hwnd -eq [IntPtr]::Zero) { throw 'No settled foreground fixture frame with a visible loaded internal page' }
[Console]::Error.WriteLine('Lifecycle: settled exact frame; validating before close.')
Assert-OwnedForeground 'before-existing-review-check'
$root=Get-Root $hwnd
$existing=Find-UniqueId $root 'smart-close-dialog'
if ($existing -and (Test-Visible $existing)) { throw 'Existing window review before requested close' }
Assert-OwnedForeground 'before-WM_CLOSE'
# Exact native equivalent of CloseMainWindow (WM_CLOSE); no process-wide or
# guessed main-window dispatch, no second request if the review keeps it open.
$requestTicks=[DateTime]::UtcNow.Ticks
$watch.Restart()
if (-not [LifecycleFrame]::PostMessageW($hwnd,0x0010,[IntPtr]::Zero,[IntPtr]::Zero)) { throw 'Exact frame rejected WM_CLOSE' }
[Console]::Error.WriteLine('Lifecycle: one exact WM_CLOSE dispatched; observing actual destruction.')
$confirmed=$false;$category='target still open';$observation='review-ready'
$Ordinal=1 # the only permitted non-clean synthetic row is Home at index zero
$limit=if ($ExpectedCount -eq 2) {20} else {10}
do {
    $proc.Refresh()
    $remaining=@(Get-Frames)
    $targetAlive=[LifecycleFrame]::IsWindow($hwnd)
    if (Test-FixtureCloseOutcome $initial ($hwnd.ToInt64()) $remaining $proc.HasExited $targetAlive) {
        if ($remaining.Count) {
            # Before reporting retained-sibling success, prove the original
            # bound process/image is still live and resample exact native
            # inventory. This stays passive; never inspect or focus a sibling.
            Assert-Owner
            $fresh=@(Get-Frames)
            if (-not (Test-FixtureCloseOutcome $initial ($hwnd.ToInt64()) $fresh $proc.HasExited ([LifecycleFrame]::IsWindow($hwnd)))) {
                throw 'Retained sibling outcome changed before receipt'
            }
            $remaining=$fresh
        }
        # The parent owns the original Process from Start and checks its exit
        # code; this independent observer proves only its bound native exit.
        Write-Output "PASS: exact requested frame destroyed; siblings=$($remaining.Count); explicitReview=$confirmed; requestTicks=$requestTicks"
        exit 0
    }
    $focus=Get-FixtureCloseFocus $initial ($hwnd.ToInt64()) ([LifecycleFrame]::GetForegroundWindow().ToInt64())
    $next=Advance-FixtureCloseObservation $observation $focus $confirmed
    if (-not $targetAlive -and $observation -ceq 'review-ready') { $next='passive-target-destroyed' }
    if ($next -cne $observation) {
        [Console]::Error.WriteLine("Lifecycle: observation mode=$next; no further UIA reads or actions.")
        $observation=$next
    }
    if ($observation -cne 'review-ready') {
        # Observe only exact frame destruction, sibling survival and process
        # exit. Never inspect a new foreground review or return to the old
        # control even if focus later returns to the requested frame.
        $category=$observation
    } elseif ($hwnd.ToInt64() -in $remaining) {
        $s=$null
        try {
            Assert-OwnedForeground 'before-review-read'
            $s=Read-Review
        } catch {
            # Only an actual native destruction or the precise foreground-loss
            # exception during read-only lookup permits passive observation.
            # Any other live-frame failure, including a changed owner or
            # unexpected inventory, still stops. Review admission and Invoke
            # below are deliberately outside this catch.
            if ([LifecycleFrame]::IsWindow($hwnd)) {
                $lost=$_.Exception.Data['LiteRustFixtureFocusLoss']
                if ($lost -cnotin @('original-sibling','none','foreign-or-other')) { throw }
                $observation=Advance-FixtureCloseObservation $observation $lost $false
                $category=$observation
                [Console]::Error.WriteLine("Lifecycle: observation mode=$observation during read; no further UIA reads or actions.")
            } else {
                $s=$null;$observation='passive-target-destroyed';$category=$observation
                [Console]::Error.WriteLine('Lifecycle: target destroyed during read; no further UIA reads or actions.')
            }
        }
        if ($observation -ceq 'review-ready' -and $s -and $s.visible) {
            $category='visible review not actionable'
            if ($s.enabled -and $s.focused) {
                [Console]::Error.WriteLine('Lifecycle: actionable review found; verifying exact unchanged review and foreground before one Invoke.')
                Invoke-FixtureHomeReview $hasHome $s { Read-Review } {
                    param($review)
                    $pattern=$review.target.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern)
                    Assert-OwnedForeground 'before-review-invoke'
                    $pattern.Invoke()
                }
                $confirmed=$true
                $observation=Advance-FixtureCloseObservation $observation 'target' $confirmed
                $category=$observation
                [Console]::Error.WriteLine('Lifecycle: explicit review Invoke completed; passive observation only.')
            }
        }
    } else { $category=if ($targetAlive) {'target hidden or disabled; not destroyed'} else {'awaiting normal final process exit'} }
    Start-Sleep -Milliseconds 100
} while ($watch.Elapsed.TotalSeconds -lt $limit)
throw "Owned lifecycle close did not complete: $category"
