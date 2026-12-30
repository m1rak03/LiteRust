# Candidate-only real upgrade/reinstall/uninstall. Refuse any existing LiteRust
# installation or profile; this is a disposable GitHub-hosted test job only.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$CandidateInstaller,
    [Parameter(Mandatory)][string]$CandidateExecutable,
    [Parameter(Mandatory)][string]$ExpectedVersion,
    [Parameter(Mandatory)][string]$EvidenceDirectory
)
$ErrorActionPreference = 'Stop'
. ([IO.Path]::Combine($PSScriptRoot,'fixture-windows-powershell.ps1'))
if (-not $IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:GITHUB_REPOSITORY -cne 'm1rak03/LiteRust' -or
    $env:GITHUB_EVENT_NAME -cnotin @('workflow_dispatch', 'push') -or
    $env:GITHUB_REF -cnotin @('refs/heads/dot/0.21.0-office-center','refs/heads/dot/0.22.0-navigation') -or
    $env:GITHUB_WORKFLOW_REF -cne "m1rak03/LiteRust/.github/workflows/windows-build.yml@$env:GITHUB_REF" -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    -not $env:RUNNER_TEMP -or -not $env:LOCALAPPDATA -or
    $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$') {
    throw 'Candidate installer test requires the checked draft disposable LiteRust GitHub Windows job'
}
$navigation = $env:GITHUB_REF -ceq 'refs/heads/dot/0.22.0-navigation'
if (($navigation -and $ExpectedVersion -cne '0.22.0') -or (-not $navigation -and $ExpectedVersion -cne '0.21.0')) {
    throw 'Candidate version does not match checked branch'
}
$installer = (Resolve-Path -LiteralPath $CandidateInstaller).Path
$candidate = (Resolve-Path -LiteralPath $CandidateExecutable).Path
if ($env:TESTED_INSTALLER_SHA256 -cnotmatch '^[a-f0-9]{64}$' -or
    $env:TESTED_BROWSER_SHA256 -cnotmatch '^[a-f0-9]{64}$' -or
    (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash.ToLowerInvariant() -cne $env:TESTED_INSTALLER_SHA256 -or
    (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash.ToLowerInvariant() -cne $env:TESTED_BROWSER_SHA256) {
    throw 'Candidate installer or executable differs from exact pre-install test inputs'
}
$evidence = (Resolve-Path -LiteralPath $EvidenceDirectory).Path
$runnerTemp = (Resolve-Path -LiteralPath $env:RUNNER_TEMP).Path
if (-not $evidence.StartsWith($runnerTemp.TrimEnd('\') + '\',[StringComparison]::OrdinalIgnoreCase)) {
    throw 'Evidence must be stored in the owned temporary runner directory'
}
$folder = Join-Path $env:LOCALAPPDATA 'Programs\LiteRust'
$profile = Join-Path $env:LOCALAPPDATA 'LiteRustBrowser'
$profileFile = Join-Path $profile 'browser-data.json'
$marker = Join-Path $profile 'upgrade-marker.txt'
$log = Join-Path $profile 'diagnostics\startup.log'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust'
$productRegistry = 'HKCU:\Software\LiteRust'
$urlRegistry = 'HKCU:\Software\Classes\LiteRust.URL'
$registeredApps = 'HKCU:\Software\RegisteredApplications'
$desktop = [Environment]::GetFolderPath('Desktop')
$programs = [Environment]::GetFolderPath('Programs')
$desktopLink = Join-Path $desktop 'LiteRust.lnk'
$menuLink = Join-Path $programs 'LiteRust\LiteRust.lnk'
foreach ($existing in @($folder,$profile,$registry,$productRegistry,$urlRegistry,$desktopLink,$menuLink)) {
    if (Test-Path -LiteralPath $existing) {
        throw "Existing LiteRust data or installation; refusing to use non-virgin fixture $existing"
    }
}
if ($null -ne (Get-ItemProperty -LiteralPath $registeredApps -Name 'LiteRust' -ErrorAction SilentlyContinue)) {
    throw 'Existing LiteRust registration; refusing to run'
}
$caseRoot = Join-Path $runnerTemp ('literust-office-upgrade-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $caseRoot | Out-Null
$stableVersion = '0.20.0'
$stableSize = 333816687
$stableSha = '7f68a57fe3d6fac866c1cb37c2a561079ac035e18319536b17c13bb05f9bda92'
if ($navigation) {
    & (Join-Path $PSScriptRoot 'test-navigation-candidate-review.ps1')
    $stableVersion = '0.21.0'
    $stableSize = 334044893
    $stableSha = 'b857af726781910e7885023fcefc264d85ec40aa23e49ff3f1d1327c52f9c10b'
}
$stableName = "LiteRust-$stableVersion-Setup-x64.exe"
$stableInstaller = Join-Path $caseRoot $stableName
# Official exact previously approved stable release, never latest.
Invoke-WebRequest "https://github.com/m1rak03/LiteRust/releases/download/v$stableVersion/$stableName" -OutFile $stableInstaller
if ((Get-Item -LiteralPath $stableInstaller).Length -ne $stableSize -or
    (Get-FileHash -LiteralPath $stableInstaller -Algorithm SHA256).Hash.ToLowerInvariant() -cne $stableSha) {
    throw 'Pinned stable installer size or SHA256 mismatch'
}
$fixturePreference = 'duckduckgo'
$fixtureBookmarkTitle = 'Office candidate stable bookmark'
$fixtureHistoryTitle = 'Office candidate stable history'
$fixtureMarker = 'office-candidate-fixture-' + [Guid]::NewGuid().ToString('N')

function Select-FixtureNodeExecutable([object[]]$Applications) {
    # The hosted runner can have several native Node installations in PATH.
    # Use its normal first application, never project .Source over the array.
    if ($Applications.Count -lt 1) { throw 'No native node.exe for the owned navigation fixture' }
    $application = $Applications[0]
    if ($application -isnot [Management.Automation.ApplicationInfo] -or
        $application.CommandType -ne [Management.Automation.CommandTypes]::Application) {
        throw 'Navigation fixture launcher is not a native application'
    }
    $source = $application.Source
    if ($source -isnot [string] -or [string]::IsNullOrWhiteSpace($source) -or
        -not [IO.Path]::IsPathFullyQualified($source)) {
        throw 'Navigation fixture launcher did not resolve to one absolute path'
    }
    $resolved = [IO.Path]::GetFullPath($source)
    if (-not [string]::Equals([IO.Path]::GetFileName($resolved),'node.exe',[StringComparison]::OrdinalIgnoreCase) -or
        -not [IO.File]::Exists($resolved)) {
        throw 'Navigation fixture launcher is not an existing native node.exe'
    }
    return $resolved
}
function Resolve-FixtureNodeExecutable {
    $applications = @(Get-Command -Name node.exe -CommandType Application -ErrorAction Stop)
    return Select-FixtureNodeExecutable $applications
}
function Invoke-VerifiedInstaller([string]$Path, [string]$Arguments = '/S') {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru
    if (-not $process.WaitForExit(180000)) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        throw "Installer timed out: $Path"
    }
    $process.Refresh()
    if ($process.ExitCode -ne 0) { throw "Installer exited $($process.ExitCode): $Path" }
}
function Assert-RegisteredVersion([string]$Version) {
    if ((Get-ItemProperty -LiteralPath $registry).DisplayVersion -cne $Version) {
        throw "Installer registered the wrong version (expected $Version)"
    }
}
function Wait-BrowserReady([System.Diagnostics.Process]$Process) {
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    while ([DateTime]::UtcNow -lt $deadline) {
        $Process.Refresh()
        if ($Process.HasExited) { throw 'Browser exited before readiness' }
        if ($Process.MainWindowHandle -ne 0 -and (Test-Path -LiteralPath $log -PathType Leaf) -and
            (Get-Content -LiteralPath $log -Raw) -match 'New tab document ready') { return }
        Start-Sleep -Milliseconds 500
    }
    throw 'Browser did not open a native window and New Tab in 60 seconds'
}
function Read-FixtureProfileBytes([scriptblock]$ReadOnce = { return ,([IO.File]::ReadAllBytes($profileFile)) }) {
    # The stable browser is intentionally still running for the live-upgrade
    # gate. A concurrent atomic profile write can briefly deny ReadAllBytes.
    # Retry only this already-owned fixture's exact read, never a backup,
    # decryption, JSON parsing, or preference/bookmark/history/marker check.
    for ($attempt = 0; $attempt -le 50; $attempt++) {
        try {
            [byte[]]$bytes = & $ReadOnce
            return ,$bytes
        } catch {
            $failure = $_.Exception
            while (($failure -is [System.Management.Automation.MethodInvocationException] -or
                    $failure -is [Reflection.TargetInvocationException]) -and $null -ne $failure.InnerException) {
                $failure = $failure.InnerException
            }
            if (($failure -isnot [IO.IOException] -and $failure -isnot [UnauthorizedAccessException]) -or
                $failure.HResult -notin @(0x80070005, 0x80070020, 0x80070021) -or $attempt -eq 50) {
                throw
            }
            # Access denied, sharing violation or lock violation: at most
            # 50 short waits (five seconds), then the original failure stands.
            Start-Sleep -Milliseconds 100
        }
    }
}
function Get-NavigationVisit($Saved, [string]$Url) {
    if (@($Saved.history_tree.nodes | Where-Object { $_.url -ceq 'https://history-upgrade.invalid/' }).Count) {
        throw 'Old flat chronology was turned into an invented graph node'
    }
    $rows = @($Saved.history_tree.nodes | Where-Object { $_.url -ceq $Url })
    if ($rows.Count -eq 0) { return }
    $n = $rows[0]
    if ($rows.Count -ne 1 -or $n.id -le 0 -or $n.visited_at -le 0 -or
        $Saved.history_tree.high_water -lt $n.id -or $null -ne $n.parent_id) {
        throw 'Invalid observed navigation identity or invented parent'
    }
    if ($n.title -ceq 'Fixture evidence') { return "$($n.id):$($n.visited_at)" }
}

function Get-FixtureCloseOrdinal($Saved, [string]$Url) {
    # new_tab startup creates one virtual Home; --open-url appends the
    # real active evidence page before deferred InitializePages. No other
    # layout or unproved page title is admitted for this installed review.
    if ($Url -cnotmatch '^http://127\.0\.0\.1:[1-9][0-9]{0,4}/[a-f0-9]{32}/evidence$' -or
        @($Saved.additional_windows | Where-Object { $null -ne $_ }).Count -or $Saved.tabs.Count -ne 2 -or
        $Saved.tabs[0].url -cne 'literust://newtab' -or $Saved.tabs[1].url -cne $Url -or
        $Saved.tabs[1].title -cne 'Fixture evidence' -or $Saved.active -ne 1) {
        throw 'Unexpected exact two-tab loopback fixture layout before review'
    }
    return 2
}

function Test-FixtureToolbarReady([string[]]$Lines,[bool]$HasFrame) {
    return $HasFrame -and ($Lines -ccontains 'Toolbar JavaScript ready')
}

function Get-OwnedReviewProgress([string]$Diagnostic) {
    # Only the exact fixed markers from our helper are eligible. Do not log
    # child output, exception text, URLs, window labels or executable paths.
    $stage = 'unreported'
    $refusal = $null
    $inventory = $null
    foreach ($line in ($Diagnostic -split '\r?\n')) {
        switch -CaseSensitive -Exact ($line) {
            'candidate review: child started' { $stage = 'started' }
            'candidate review: checked host environment' { $stage = 'host-checked' }
            'candidate review: loaded in-box UIA assemblies' { $stage = 'uia-loaded' }
            'candidate review: exact foreground image verified; requesting close once' { $stage = 'image-verified' }
            'candidate review: close request dispatched once' { $stage = 'close-requested' }
            'candidate review: no complete review dialog/control sample' { $stage = 'no-controls' }
            'candidate review: waiting for visible enabled focused review' { $stage = 'waiting-ready' }
            'candidate review: actionable control sample' { $stage = 'actionable' }
            'candidate review: checking first review' { $stage = 'first-check' }
            'candidate review: reading second review' { $stage = 'second-read' }
            'candidate review: checking second review' { $stage = 'second-check' }
            'candidate review: checking unchanged identity' { $stage = 'identity-check' }
            'candidate review: reading Invoke pattern' { $stage = 'pattern' }
            'candidate review: checking foreground before Invoke' { $stage = 'foreground-check' }
            'candidate review: matching unchanged review and exact owner verified; invoking once' { $stage = 'before-invoke' }
            'candidate review: review Invoke returned' { $stage = 'invoke-returned' }
        }
        if ($line -cmatch '^candidate review refusal: (identity|title|inventory|buttons|focus|enabled|visible|identity-changed|owner)$') {
            $refusal = $Matches[1]
        }
        if ($line -cmatch '^candidate review inventory: (status=(?:missing|mismatch|conflict|oversize|ambiguous);help=(?:none|match|other-tab|both-tabs|edited|other);full=(?:none|match|other-tab|both-tabs|edited|other);pattern=(?:none|match|other-tab|both-tabs|edited|other);name=(?:none|match|other-tab|both-tabs|edited|other);leaf=(?:none|match|other-tab|both-tabs|edited|other))$') {
            $inventory = $Matches[1]
        }
    }
    if ($refusal -ceq 'inventory' -and $inventory) { return "$stage; refusal=$refusal; $inventory" }
    if ($refusal) { return "$stage; refusal=$refusal" }
    return $stage
}

function Invoke-OwnedReviewHelper([Diagnostics.ProcessStartInfo]$Spec, [string]$TracePath) {
    # The windowless child has no guaranteed console. Drain BOTH streams while
    # running; preserve its exact synthetic receipt/diagnostics even on failure.
    $Spec.RedirectStandardOutput = $true
    $Spec.RedirectStandardError = $true
    'parent: starting owned review helper' | Set-Content -LiteralPath $TracePath -Encoding utf8NoBOM
    $driver = [Diagnostics.Process]::Start($Spec)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    try {
        $out = $driver.StandardOutput.ReadToEndAsync()
        $err = $driver.StandardError.ReadToEndAsync()
        $left = [int][Math]::Max(0, 20000 - $watch.ElapsedMilliseconds)
        if (-not $driver.WaitForExit($left)) {
            'parent: helper timed out; no review receipt' | Add-Content -LiteralPath $TracePath
            $driver.Kill() # helper only; a timeout cannot certify the browser closed
            throw 'Timed out reading the exact owned window review'
        }
        "parent: helper exit=$($driver.ExitCode)" | Add-Content -LiteralPath $TracePath
        $left = [int][Math]::Max(0, 20000 - $watch.ElapsedMilliseconds)
        if (-not [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($out,$err),$left)) {
            'parent: helper diagnostic streams did not finish within original deadline' | Add-Content -LiteralPath $TracePath
            throw 'Owned review helper diagnostic streams timed out'
        }
        if ($out.Result.Length -gt 8192 -or $err.Result.Length -gt 32768) {
            'parent: unexpected synthetic helper diagnostic size' | Add-Content -LiteralPath $TracePath
            throw 'Owned review helper produced oversized diagnostics'
        }
        @('helper stdout:',$out.Result,'helper stderr:',$err.Result) | Add-Content -LiteralPath $TracePath
        if ($driver.ExitCode -ne 0) {
            $stage = Get-OwnedReviewProgress $err.Result
            throw "Owned candidate review helper exit=$($driver.ExitCode); stage=$stage; see navigation-reviewed-close-driver.txt"
        }
        if ($out.Result.Trim() -cne 'Confirmed one matching review on the owned installed candidate; process exit checked by caller.') {
            throw 'Owned helper exited without exact explicit visible-review receipt'
        }
    } finally { $driver.Dispose() }
}

function Close-InstalledVisitWithReview([System.Diagnostics.Process]$Process, [int]$Ordinal) {
    $Process.Refresh()
    if ($Process.HasExited -or $Process.MainWindowHandle -eq [IntPtr]::Zero) { throw 'Installed fixture window lost' }
    # Use the in-box .NET Framework Windows PowerShell UIA client in a separate
    # non-interactive, windowless helper. The parent bounds even a blocked provider.
    $spec = [Diagnostics.ProcessStartInfo]::new()
    $spec.FileName = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    Set-FixtureSystemPowerShellModules $spec $env:SystemRoot
    $spec.UseShellExecute = $false
    $spec.CreateNoWindow = $true
    foreach ($arg in @('-NoLogo','-NoProfile','-NonInteractive','-MTA','-File',
        (Join-Path $PSScriptRoot 'candidate-close-reviewed-window.ps1'),'-OwnerId',$Process.Id,
        '-StartTicks',$Process.StartTime.ToUniversalTime().Ticks,'-Frame',$Process.MainWindowHandle.ToInt64(),
        '-Ordinal',$Ordinal)) { $spec.ArgumentList.Add([string]$arg) }
    $trace = Join-Path $evidence 'navigation-reviewed-close-driver.txt'
    Invoke-OwnedReviewHelper $spec $trace
    'parent: exact explicit review receipt accepted; waiting for original browser exit' | Add-Content -LiteralPath $trace
    if (-not $Process.WaitForExit(15000)) {
        'parent: original browser remained alive after review' | Add-Content -LiteralPath $trace
        throw 'Installed browser remained alive after explicit visible review'
    }
    $Process.Refresh()
    "parent: original browser exit=$($Process.ExitCode)" | Add-Content -LiteralPath $trace
    if ($Process.ExitCode -ne 0) { throw "Installed browser exited abnormally after visible review: $($Process.ExitCode)" }
}

function Assert-FixtureProfile([switch]$PassThru, [switch]$ReviewOrdinal) {
    Add-Type -AssemblyName System.Security.Cryptography.ProtectedData
    [byte[]]$bytes = Read-FixtureProfileBytes
    [byte[]]$magic = [Text.Encoding]::ASCII.GetBytes("LiteRustDPAPI1`0")
    if ($bytes.Length -le $magic.Length -or
        [Text.Encoding]::ASCII.GetString($bytes,0,$magic.Length) -cne "LiteRustDPAPI1`0") {
        throw 'Browser profile is not DPAPI encrypted'
    }
    $plain = [Security.Cryptography.ProtectedData]::Unprotect(
        [byte[]]$bytes[$magic.Length..($bytes.Length-1)], $null,
        [Security.Cryptography.DataProtectionScope]::CurrentUser)
    $saved = [Text.Encoding]::UTF8.GetString($plain) | ConvertFrom-Json
    if ($saved.search_engine -cne $fixturePreference -or
        @($saved.bookmarks | Where-Object { $_.url -ceq 'https://stable-upgrade.invalid/' -and $_.title -ceq $fixtureBookmarkTitle }).Count -ne 1 -or
        @($saved.history | Where-Object { $_.url -ceq 'https://history-upgrade.invalid/' -and $_.title -ceq $fixtureHistoryTitle }).Count -ne 1 -or
        (Get-Content -LiteralPath $marker -Raw).Trim() -cne $fixtureMarker) {
        throw 'Stable profile preference, bookmark, history or marker was lost'
    }
    if ($navigation) {
        if ($saved.browser_settings.startup -cne 'new_tab') { throw 'Fixture startup preference was lost' }
        $visit = Get-NavigationVisit $saved $visitUrl
        if ($expectedVisit -and $visit -cne $expectedVisit) { throw 'Original navigation visit was not preserved' }
        if ($ReviewOrdinal) { return Get-FixtureCloseOrdinal $saved $visitUrl }
        if ($PassThru) { return $visit }
    }
}
function Assert-CandidatePayload {
    $candidateDir = Split-Path -Parent $candidate
    foreach ($name in @('literust-browser.exe','WebView2Loader.dll','xray.exe','XRAY-LICENSE.txt','XRAY-SOURCE.txt','sing-box.exe','libcronet.dll','system-vpn.ps1')) {
        $installed = Join-Path $folder $name
        $expected = Join-Path $candidateDir $name
        if ((Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash -cne
            (Get-FileHash -LiteralPath $expected -Algorithm SHA256).Hash) {
            throw "Installed payload hash differs from the tested candidate: $name"
        }
    }
    foreach ($name in @('literust.ico','Uninstall.exe','XRAY-LICENSE.txt','SINGBOX-LICENSE.txt','SINGBOX-SOURCE.txt','SINGBOX-COPYING.txt')) {
        if (-not (Test-Path -LiteralPath (Join-Path $folder $name) -PathType Leaf)) {
            throw "Missing installed package member: $name"
        }
    }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($link in @($desktopLink,$menuLink)) {
        if (-not (Test-Path -LiteralPath $link -PathType Leaf) -or
            $shell.CreateShortcut($link).TargetPath -ne (Join-Path $folder 'literust-browser.exe')) {
            throw 'Installed shortcut does not target the verified candidate'
        }
    }
}

$oldApp = $null
$newApp = $null
$pageServer = $null
$visitUrl = 'not-yet-created'
$expectedVisit = $null
try {
    Invoke-VerifiedInstaller $stableInstaller
    Assert-RegisteredVersion $stableVersion
    if (Test-Path -LiteralPath $profileFile) { throw 'Stable fixture profile was not virgin before seeding' }
    & "$PSScriptRoot/benchmark-release-windows.ps1" -OldExe (Join-Path $folder 'literust-browser.exe') -NewExe $candidate -OldVersion $stableVersion -OldBaselineContract modern -NewVersion $ExpectedVersion -OutputPath (Join-Path $evidence 'stable-candidate-benchmark.csv')
    New-Item -ItemType Directory -Path $profile -Force | Out-Null
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $seed = @{search_engine=$fixturePreference; account_prompt_seen=$true;
      bookmarks=@(@{url='https://stable-upgrade.invalid/'; title=$fixtureBookmarkTitle; added_at=$now});
      history=@(@{url='https://history-upgrade.invalid/'; title=$fixtureHistoryTitle; visited_at=$now})}
    if ($navigation) { $seed.browser_settings = @{startup='new_tab'; language='en'} }
    $seed | ConvertTo-Json -Depth 4 -Compress | Set-Content -LiteralPath $profileFile -Encoding utf8NoBOM
    $fixtureMarker | Set-Content -LiteralPath $marker
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $oldApp = Start-Process (Join-Path $folder 'literust-browser.exe') -PassThru
    Wait-BrowserReady $oldApp
    # The *actual stable browser* migrated the fixture to its own encrypted format.
    Assert-FixtureProfile
    Invoke-VerifiedInstaller $installer
    if (-not $oldApp.WaitForExit(5000)) { throw 'Candidate did not gracefully close running stable browser' }
    Assert-RegisteredVersion $ExpectedVersion
    Assert-CandidatePayload
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $newApp = Start-Process (Join-Path $folder 'literust-browser.exe') -PassThru
    Wait-BrowserReady $newApp
    if (-not $newApp.CloseMainWindow() -or -not $newApp.WaitForExit(15000)) {
        throw 'Candidate did not close gracefully after upgrade'
    }
    Assert-FixtureProfile
    if ($navigation) {
        # The actual installed binary must produce the new visit. Never inject a graph
        # into the old browser's profile or derive edges from its pre-existing history.
        $nonce = [Guid]::NewGuid().ToString('N')
        $records = Join-Path $caseRoot 'navigation-server.txt'
        $nodeExecutable = Resolve-FixtureNodeExecutable
        $pageServer = Start-Process -FilePath $nodeExecutable `
            -ArgumentList @('tools/candidate-navigation-page.cjs',$nonce) -PassThru -RedirectStandardOutput $records
        $deadline = [DateTime]::UtcNow.AddSeconds(10)
        do {
            if ($pageServer.HasExited) { throw 'Candidate loopback fixture exited' }
            $portLine = Get-Content -LiteralPath $records -TotalCount 1
            if ($portLine -cmatch '^[1-9][0-9]{0,4}$' -and [int]$portLine -le 65535) { break }
            if ([DateTime]::UtcNow -ge $deadline) { throw 'No owned fixture port' }
            Start-Sleep -Milliseconds 100
        } while ($true)
        $visitUrl = "http://127.0.0.1:${portLine}/$nonce/evidence"
        # The preceding candidate is already closed. Require only this
        # fresh owned launch's startup readiness, never the prior Home log.
        if (Test-Path -LiteralPath $log) { Remove-Item -LiteralPath $log -ErrorAction Stop }
        if (Test-Path -LiteralPath $log) { throw 'Prior fixture startup log remains' }
        $newApp = Start-Process -FilePath (Join-Path $folder 'literust-browser.exe') `
            -ArgumentList @('--open-url',$visitUrl) -PassThru
        $deadline = [DateTime]::UtcNow.AddSeconds(60)
        do {
            if ($newApp.HasExited -or $pageServer.HasExited) { throw 'Owned navigation fixture exited prematurely' }
            $visit = Assert-FixtureProfile -PassThru
            $newApp.Refresh()
            $startupLines=@()
            if (Test-Path -LiteralPath $log -PathType Leaf) { $startupLines=@(Get-Content -LiteralPath $log) }
            if ($visit -and (Get-Content -LiteralPath $records) -ccontains 'SERVED' -and
                (Test-FixtureToolbarReady $startupLines ($newApp.MainWindowHandle -ne 0))) { break }
            if ([DateTime]::UtcNow -ge $deadline) { throw 'No verified native visit from the installed browser' }
            Start-Sleep -Milliseconds 250
        } while ($true)
        $expectedVisit = $visit
        $ordinal = Assert-FixtureProfile -ReviewOrdinal
        Close-InstalledVisitWithReview $newApp $ordinal
        'PASS: exact owned foreground review, one explicit Close and normal installed process exit.' |
            Set-Content -LiteralPath (Join-Path $evidence 'navigation-reviewed-close.txt')
        Assert-FixtureProfile
    }
    $savedHash = (Get-FileHash -LiteralPath $profileFile -Algorithm SHA256).Hash
    Invoke-VerifiedInstaller $installer
    Assert-RegisteredVersion $ExpectedVersion
    Assert-CandidatePayload
    if ((Get-FileHash -LiteralPath $profileFile -Algorithm SHA256).Hash -cne $savedHash) {
        throw 'Reinstallation altered the closed browser profile'
    }
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $newApp = Start-Process (Join-Path $folder 'literust-browser.exe') -PassThru
    Wait-BrowserReady $newApp
    Assert-FixtureProfile
    $uninstaller = Join-Path $caseRoot 'LiteRustUninstall.exe'
    Copy-Item -LiteralPath (Join-Path $folder 'Uninstall.exe') -Destination $uninstaller
    Invoke-VerifiedInstaller $uninstaller "/S _?=$folder"
    if (-not $newApp.WaitForExit(5000)) { throw 'Uninstall did not gracefully close the running browser' }
    foreach ($path in @((Join-Path $folder 'literust-browser.exe'), (Join-Path $folder 'Uninstall.exe'), $registry, $urlRegistry,
                       (Join-Path $desktop 'LiteRust.lnk'), (Join-Path $programs 'LiteRust\LiteRust.lnk'))) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall failed to remove $path" }
    }
    if ($null -ne (Get-ItemProperty -LiteralPath $registeredApps -Name 'LiteRust' -ErrorAction SilentlyContinue)) {
        throw 'Uninstall left registered application'
    }
    Assert-FixtureProfile
    if ($navigation) {
        'PASS: real installed navigation visit retained across reinstall, restart and live uninstall; legacy history not backfilled.' |
            Set-Content -LiteralPath (Join-Path $evidence 'navigation-upgrade.txt')
    }
    Write-Output "PASS: checksum-verified $stableVersion upgrade, graceful close, native DPAPI preference/bookmark/history retained, candidate reinstall is byte-exact and live uninstall preserves the profile data"
} finally {
    foreach ($process in @($oldApp,$newApp,$pageServer)) {
        if ($null -ne $process -and -not $process.HasExited) {
            # Cleanup only the exact owned test processes started by this script.
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
    }

    foreach ($name in @('startup.log','install-close.log','install-helper.log','uninstall-close.log','uninstall-helper.log')) {
        $diagnostic = Join-Path $profile ("diagnostics\" + $name)
        if (Test-Path -LiteralPath $diagnostic -PathType Leaf) {
            Copy-Item -LiteralPath $diagnostic -Destination (Join-Path $evidence ("upgrade-" + $name)) -ErrorAction SilentlyContinue
        }
    }
}

# The invoking CI wrapper checks LASTEXITCODE. Report success explicitly
# only after all validations and the finally cleanup completed normally.
# A terminating exception above never reaches this statement.
exit 0
