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
if (-not $IsWindows -or $env:GITHUB_ACTIONS -cne 'true' -or
    $env:GITHUB_REPOSITORY -cne 'm1rak03/LiteRust' -or
    $env:GITHUB_EVENT_NAME -cnotin @('workflow_dispatch', 'push') -or
    $env:GITHUB_REF -cne 'refs/heads/dot/0.21.0-office-center' -or
    $env:RUNNER_ENVIRONMENT -cne 'github-hosted' -or
    -not $env:RUNNER_TEMP -or -not $env:LOCALAPPDATA -or
    $env:GITHUB_SHA -cnotmatch '^[a-f0-9]{40}$') {
    throw 'Candidate installer test requires the checked draft disposable LiteRust GitHub Windows job'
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
$stableName = "LiteRust-$stableVersion-Setup-x64.exe"
$stableInstaller = Join-Path $caseRoot $stableName
$stableSize = 333816687
$stableSha = '7f68a57fe3d6fac866c1cb37c2a561079ac035e18319536b17c13bb05f9bda92'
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
function Assert-FixtureProfile {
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
}
function Assert-CandidatePayload {
    $candidateDir = Split-Path -Parent $candidate
    foreach ($name in @('literust-browser.exe','WebView2Loader.dll','xray.exe','sing-box.exe','libcronet.dll','system-vpn.ps1')) {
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
try {
    Invoke-VerifiedInstaller $stableInstaller
    Assert-RegisteredVersion $stableVersion
    if (Test-Path -LiteralPath $profileFile) { throw 'Stable fixture profile was not virgin before seeding' }
    & "$PSScriptRoot/benchmark-release-windows.ps1" -OldExe (Join-Path $folder 'literust-browser.exe') -NewExe $candidate -OldVersion $stableVersion -OldBaselineContract modern -NewVersion $ExpectedVersion -OutputPath (Join-Path $evidence 'stable-candidate-benchmark.csv')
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
    Assert-CandidatePayload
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
    Assert-CandidatePayload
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
    foreach ($path in @((Join-Path $folder 'literust-browser.exe'), (Join-Path $folder 'Uninstall.exe'), $registry, $urlRegistry,
                       (Join-Path $desktop 'LiteRust.lnk'), (Join-Path $programs 'LiteRust\LiteRust.lnk'))) {
        if (Test-Path -LiteralPath $path) { throw "Uninstall failed to remove $path" }
    }
    if ($null -ne (Get-ItemProperty -LiteralPath $registeredApps -Name 'LiteRust' -ErrorAction SilentlyContinue)) {
        throw 'Uninstall left registered application'
    }
    Assert-FixtureProfile
    Write-Output "PASS: checksum-verified $stableVersion upgrade, graceful close, native DPAPI preference/bookmark/history retained, candidate reinstall is byte-exact and live uninstall preserves the profile data"
} finally {
    foreach ($process in @($oldApp,$newApp)) {
        if ($null -ne $process -and -not $process.HasExited) {
            # Cleanup only the two exact test processes started by this script.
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
