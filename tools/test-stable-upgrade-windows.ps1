# Real installer upgrade/reinstall/uninstall gate on disposable GitHub Windows runners.
# The historical .16 upgrade (or the .19 fixture before -Alpha9) must have finished first; never operate on a live user profile.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$CandidateInstaller,
    [Parameter(Mandatory)][string]$CandidateExecutable,
    [Parameter(Mandatory)][string]$ExpectedVersion,
    [switch]$Alpha9
)
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:GITHUB_REPOSITORY -cne 'm1rak03/LiteRust' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    -not $env:RUNNER_TEMP -or -not $env:LOCALAPPDATA) {
    throw 'Stable upgrade test requires a disposable LiteRust GitHub Windows runner'
}
$installer = (Resolve-Path -LiteralPath $CandidateInstaller).Path
$candidate = (Resolve-Path -LiteralPath $CandidateExecutable).Path
$folder = Join-Path $env:LOCALAPPDATA 'Programs\LiteRust'
$profile = Join-Path $env:LOCALAPPDATA 'LiteRustBrowser'
$profileFile = Join-Path $profile 'browser-data.json'
$marker = Join-Path $profile 'upgrade-marker.txt'
$previousMarker = if ($Alpha9) { 'stable-0.19-fixture' } else { 'preserve-profile' }
$fixtureMarker = if ($Alpha9) { 'alpha.9-fixture' } else { 'stable-0.19-fixture' }
$log = Join-Path $profile 'diagnostics\startup.log'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteRust'
$desktop = [Environment]::GetFolderPath('Desktop')
$programs = [Environment]::GetFolderPath('Programs')
if (-not (Test-Path -LiteralPath $marker -PathType Leaf) -or
    (Get-Content -LiteralPath $marker -Raw).Trim() -cne $previousMarker -or
    (Test-Path -LiteralPath (Join-Path $folder 'literust-browser.exe')) -or
    (Test-Path -LiteralPath (Join-Path $desktop 'LiteRust.lnk')) -or
    (Test-Path -LiteralPath (Join-Path $programs 'LiteRust\LiteRust.lnk')) -or
    (Test-Path -LiteralPath $registry)) {
    throw 'Previous synthetic upgrade/uninstall did not finish; refusing to move a profile'
}
$fixtureId = [Guid]::NewGuid().ToString('N')
$caseRoot = Join-Path $env:RUNNER_TEMP ('literust-stable-upgrade-' + $fixtureId)
New-Item -ItemType Directory -Path $caseRoot | Out-Null
# Preserve the earlier synthetic fixture with a same-volume directory rename,
# not a potentially partial cross-volume copy/delete into RUNNER_TEMP.
$legacyProfile = Join-Path $env:LOCALAPPDATA ('LiteRustBrowser-historical-' + $fixtureId)
[IO.Directory]::Move($profile, $legacyProfile)
$legacyMarker = Join-Path $legacyProfile 'upgrade-marker.txt'
if ((Get-Content -LiteralPath $legacyMarker -Raw).Trim() -cne $previousMarker) {
    throw 'Historical fixture preservation failed'
}

# Pin both published payloads. Never choose "latest" or an arbitrary version.
$stableVersion = if ($Alpha9) { '0.20.0-alpha.9' } else { '0.19.0' }
$fixturePreference = if ($Alpha9) { 'bing' } else { 'duckduckgo' }
$fixtureBookmarkTitle = "Upgrade $stableVersion bookmark"
$fixtureHistoryTitle = "Upgrade $stableVersion history"
$stableName = "LiteRust-$stableVersion-Setup-x64.exe"
$stableSha = if ($Alpha9) {
    'ff0aee16d8f254379d13653a07d8d1d8085cf4664b84547b023b5559cb84a2eb'
} else {
    'bb2a545a3f63469d827c227427ef95e1af7c799d168b38df7687b4649a0e2491'
}
& gh release download "v$stableVersion" --repo $env:GITHUB_REPOSITORY --pattern $stableName --dir $caseRoot
if ($LASTEXITCODE -ne 0) { throw 'Stable installer download failed' }
$stableInstaller = Join-Path $caseRoot $stableName
if ((Get-FileHash -LiteralPath $stableInstaller -Algorithm SHA256).Hash.ToLowerInvariant() -cne $stableSha) {
    throw 'Stable installer SHA256 does not match the pinned official release'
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
function Assert-FixtureProfile {
    Add-Type -AssemblyName System.Security.Cryptography.ProtectedData
    [byte[]]$bytes = [IO.File]::ReadAllBytes($profileFile)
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
}
function Assert-CandidateExecutable {
    $installed = Join-Path $folder 'literust-browser.exe'
    if ((Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash -cne
        (Get-FileHash -LiteralPath $candidate -Algorithm SHA256).Hash) {
        throw 'Installed executable hash differs from the release candidate'
    }
}

$oldApp = $null
$newApp = $null
try {
    Invoke-VerifiedInstaller $stableInstaller
    Assert-RegisteredVersion $stableVersion
    if (Test-Path -LiteralPath $profileFile) { throw 'Stable fixture profile was not virgin before seeding' }
    New-Item -ItemType Directory -Path $profile -Force | Out-Null
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    @{search_engine=$fixturePreference; account_prompt_seen=$true;
      bookmarks=@(@{url='https://stable-upgrade.invalid/'; title=$fixtureBookmarkTitle; added_at=$now});
      history=@(@{url='https://history-upgrade.invalid/'; title=$fixtureHistoryTitle; visited_at=$now})} |
        ConvertTo-Json -Depth 4 -Compress | Set-Content -LiteralPath $profileFile -Encoding utf8NoBOM
    $fixtureMarker | Set-Content -LiteralPath $marker
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $oldApp = Start-Process (Join-Path $folder 'literust-browser.exe') -PassThru
    Wait-BrowserReady $oldApp
    # The *actual stable browser* migrated the fixture to its own encrypted format.
    Assert-FixtureProfile
    Invoke-VerifiedInstaller $installer
    if (-not $oldApp.WaitForExit(5000)) { throw 'Candidate did not gracefully close running stable browser' }
    Assert-RegisteredVersion $ExpectedVersion
    Assert-CandidateExecutable
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $newApp = Start-Process (Join-Path $folder 'literust-browser.exe') -PassThru
    Wait-BrowserReady $newApp
    if (-not $newApp.CloseMainWindow() -or -not $newApp.WaitForExit(15000)) {
        throw 'Candidate did not close gracefully after upgrade'
    }
    Assert-FixtureProfile
    $savedHash = (Get-FileHash -LiteralPath $profileFile -Algorithm SHA256).Hash
    Invoke-VerifiedInstaller $installer
    Assert-RegisteredVersion $ExpectedVersion
    Assert-CandidateExecutable
    if ((Get-FileHash -LiteralPath $profileFile -Algorithm SHA256).Hash -cne $savedHash) {
        throw 'Reinstallation altered the closed browser profile'
    }
    Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue
    $newApp = Start-Process (Join-Path $folder 'literust-browser.exe') -PassThru
    Wait-BrowserReady $newApp
    $uninstaller = Join-Path $caseRoot 'LiteRustUninstall.exe'
    Copy-Item -LiteralPath (Join-Path $folder 'Uninstall.exe') -Destination $uninstaller
    Invoke-VerifiedInstaller $uninstaller "/S _?=$folder"
    if (-not $newApp.WaitForExit(5000)) { throw 'Uninstall did not gracefully close the running browser' }
    foreach ($path in @((Join-Path $folder 'literust-browser.exe'), $registry,
                       (Join-Path $desktop 'LiteRust.lnk'), (Join-Path $programs 'LiteRust\LiteRust.lnk'))) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall failed to remove $path" }
    }
    Assert-FixtureProfile
    if ((Get-Content -LiteralPath $legacyMarker -Raw).Trim() -cne $previousMarker) { throw 'Historical fixture changed' }
    Write-Output "PASS: checksum-verified $stableVersion upgrade, graceful close, native DPAPI preference/bookmark/history retained, candidate reinstall is byte-exact and live uninstall preserves the profile data"
} finally {
    foreach ($process in @($oldApp,$newApp)) {
        if ($null -ne $process -and -not $process.HasExited) {
            # Cleanup only the two exact test processes started by this script.
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
    }
}
